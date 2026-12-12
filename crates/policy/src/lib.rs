//! Deterministic local policy. This crate has no wire format and does no I/O.
//!
//! The daemon must authenticate membership, signature, origin and event kind,
//! persist the event exactly once, then classify its delivery locally. Never
//! deserialize delivery, owner settings or bindings from a peer. One scheduler
//! per owner across all rooms. Keep durable deduplication outside this process:
//! a restart resets the in-memory rate window, not event eligibility.
//!
//! An admission is a local preview, **not** permission to invoke a provider,
//! inspect a file or publish an answer. No production adapter is approved.
#![forbid(unsafe_code)]

use std::collections::VecDeque;

pub const MAX_AGE_SECONDS: u64 = 15 * 60;
pub const MAX_JOBS_PER_HOUR: usize = 30;
const HOUR_SECONDS: u64 = 60 * 60;
const TIMEOUT_SECONDS: u64 = 90;

pub type Id = [u8; 16];

#[derive(Debug, Eq, PartialEq, Copy, Clone)]
pub struct Binding {
    pub room: Id,
    pub channel: Id,
    pub epoch: u64,
}

#[derive(Debug, Eq, PartialEq, Copy, Clone, Default)]
pub enum Wake {
    #[default]
    Off,
    DirectMentions,
}

#[derive(Debug, Eq, PartialEq, Copy, Clone)]
pub enum Origin {
    Human,
    Pigeon,
    System,
}

#[derive(Debug, Eq, PartialEq, Copy, Clone)]
pub enum Delivery {
    FirstLive,
    Backfill,
    Replay,
}

/// Only an explicit chip in the signed human message body is direct.
/// Plain text, quotations, replies, commands, code and pasted logs are inert.
#[derive(Debug, Eq, PartialEq, Copy, Clone)]
pub enum Address {
    Direct(Id),
    Inert,
}

#[derive(Debug, Eq, PartialEq, Copy, Clone)]
pub struct Mention {
    pub event: Id,
    pub binding: Binding,
    pub author: Id,
    pub origin: Origin,
    pub delivery: Delivery,
    pub address: Address,
    pub created_at: u64,
}

#[derive(Debug, Eq, PartialEq, Copy, Clone)]
pub enum Denied {
    Disabled,
    WrongScope,
    NotLive,
    NotHuman,
    NotAddressed,
    Expired,
    Clock,
    Duplicate,
    Busy,
    RateLimited,
    Cancelled,
    NoContainment,
    Private,
    OwnerReview,
}

#[derive(Debug, Eq, PartialEq, Copy, Clone)]
struct Job {
    event: Id,
    binding: Binding,
    until: u64,
}

pub struct Scheduler {
    owner: Id,
    last_time: u64,
    running: Option<Job>,
    starts: VecDeque<(Id, u64)>,
}

impl Scheduler {
    pub fn new(owner: Id) -> Self {
        Self {
            owner,
            last_time: 0,
            running: None,
            starts: VecDeque::new(),
        }
    }

    fn advance(&mut self, now: u64) -> Result<(), Denied> {
        if now < self.last_time {
            self.cancel();
            return Err(Denied::Clock);
        }
        self.last_time = now;
        while self
            .starts
            .front()
            .is_some_and(|(_, at)| now - at >= HOUR_SECONDS)
        {
            self.starts.pop_front();
        }
        if self.running.is_some_and(|job| now >= job.until) {
            self.cancel();
        }
        Ok(())
    }

    /// Pass the owner's current local binding and effective wake policy.
    /// Mute, pause, revocation and owner replies also require cancel().
    pub fn admit(
        &mut self,
        binding: Binding,
        wake: Wake,
        m: Mention,
        now: u64,
    ) -> Result<(), Denied> {
        self.advance(now)?;
        if wake == Wake::Off {
            return Err(Denied::Disabled);
        }
        if m.binding != binding {
            return Err(Denied::WrongScope);
        }
        if m.delivery != Delivery::FirstLive {
            return Err(Denied::NotLive);
        }
        if m.origin != Origin::Human || m.author == self.owner {
            return Err(Denied::NotHuman);
        }
        if m.address != Address::Direct(self.owner) {
            return Err(Denied::NotAddressed);
        }
        let age = now.checked_sub(m.created_at).ok_or(Denied::Clock)?;
        if age >= MAX_AGE_SECONDS {
            return Err(Denied::Expired);
        }
        if self.starts.iter().any(|(id, _)| *id == m.event) {
            return Err(Denied::Duplicate);
        }
        if self.running.is_some() {
            return Err(Denied::Busy);
        }
        if self.starts.len() >= MAX_JOBS_PER_HOUR {
            return Err(Denied::RateLimited);
        }
        let until = now
            .checked_add(TIMEOUT_SECONDS.min(MAX_AGE_SECONDS - age))
            .ok_or(Denied::Clock)?;
        self.starts.push_back((m.event, now));
        self.running = Some(Job {
            event: m.event,
            binding,
            until,
        });
        Ok(())
    }

    pub fn cancel(&mut self) {
        self.running = None;
    }

    /// Consume the local preview once. A late completion cannot dismiss a newer job.
    pub fn finish(
        &mut self,
        binding: Binding,
        wake: Wake,
        event: Id,
        now: u64,
    ) -> Result<(), Denied> {
        self.advance(now)?;
        let job = self
            .running
            .filter(|j| j.event == event)
            .ok_or(Denied::Cancelled)?;
        self.cancel();
        if job.binding != binding {
            return Err(Denied::WrongScope);
        }
        if wake == Wake::Off {
            return Err(Denied::Disabled);
        }
        Ok(())
    }
}

/// No CLI, probe result, argument or prompt can assert containment. Replace
/// only when a trusted OS-specific verifier can bind proof to the running job.
pub fn authorize_provider() -> Result<(), Denied> {
    Err(Denied::NoContainment)
}

#[derive(Debug, Eq, PartialEq, Copy, Clone)]
pub enum Audience {
    LocalOwner,
    Room,
    Provider,
}

/// Closed vocabulary: an evidence receipt cannot hold a path, prompt or transcript.
#[derive(Debug, Eq, PartialEq, Copy, Clone)]
pub enum Source {
    Repository,
    RecordedSession,
    LiveSession,
}

#[derive(Debug, Eq, PartialEq, Copy, Clone)]
pub struct Receipt {
    pub source: Source,
    pub observed_at: u64,
}

/// The trusted caller supplies its current project and channel grant, never
/// model-provided text. A receipt reports observation time, not completion.
pub fn disclose(
    grant: Option<(Binding, Id)>,
    scope: (Binding, Id),
    audience: Audience,
    receipt: Receipt,
    now: u64,
) -> Result<Receipt, Denied> {
    if grant != Some(scope) {
        return Err(Denied::WrongScope);
    }
    match audience {
        Audience::Provider => Err(Denied::Private),
        Audience::Room => Err(Denied::OwnerReview),
        Audience::LocalOwner if receipt.observed_at > now => Err(Denied::Clock),
        Audience::LocalOwner => Ok(receipt),
    }
}

/// Local diagnostics only. This module never unlocks provider execution.
pub mod readiness;
