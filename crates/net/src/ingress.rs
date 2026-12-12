//! Shared, nonwaiting admission budget for one daemon, not one connection.
//!
//! Call [`Ingress::begin`] after TLS with the authenticated remote key, before
//! dispatching work. After [`Attempt::admit`] succeeds, read **one** stream with
//! a hard [`MAX_FRAME`] limit and a timeout no longer than [`ReadPermit::remaining`].
//! A permit cannot interrupt I/O: the transport must cancel a slow stream, drop
//! the permit on disconnect and separately bound handshakes and transport buffers.
//! No rate ticket is refunded on a bad signature, timeout or cancellation.
//!
//! Each admitted read costs a full frame even if truncated: two in flight,
//! eight burst and four per second per device across rooms and reconnects.
//! At most 16 reads or admission checks may run at once. Neither a rate ticket
//! nor a successful admission check authorizes persistence or an ACK.

use super::{Denied, Key, Link, Roster, VerifiedEvent, MAX_FRAME};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

pub const READ_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_ACTIVE: usize = 16;
const MAX_PEERS: usize = 64;
const PEER_ACTIVE: usize = 2;
const IDLE: Duration = Duration::from_secs(60);
const GLOBAL_INTERVAL: Duration = Duration::from_millis(10);
const GLOBAL_BURST: u32 = 100;
const PEER_INTERVAL: Duration = Duration::from_millis(250);
const PEER_BURST: u32 = 8;

/// A token bucket storing *time*, so fractional credits survive frequent checks.
#[derive(Clone, Copy)]
struct Budget {
    last: Instant,
    credit: Duration,
    active: usize,
}

impl Budget {
    fn new(now: Instant, credit: Duration) -> Self {
        Self {
            last: now,
            credit,
            active: 0,
        }
    }

    fn reserve(
        &mut self,
        now: Instant,
        interval: Duration,
        burst: u32,
        max: usize,
    ) -> Result<(), Denied> {
        let elapsed = now.checked_duration_since(self.last).ok_or(Denied)?;
        let available = self.credit.saturating_add(elapsed).min(interval * burst);
        if self.active >= max || available < interval {
            return Err(Denied);
        }
        self.credit = available - interval;
        self.last = now;
        self.active += 1;
        Ok(())
    }
}

struct State {
    global: Budget,
    peers: HashMap<Key, Budget>,
}

impl State {
    fn reserve_peer(&mut self, remote: Key, now: Instant) -> Result<(), Denied> {
        // Reclaim only idle devices after full refill. Never evict a live peer's
        // bucket to accommodate a new device or to reset an exhausted budget.
        if self.peers.len() == MAX_PEERS && !self.peers.contains_key(&remote) {
            self.peers
                .retain(|_, b| b.active != 0 || now.saturating_duration_since(b.last) < IDLE);
            if self.peers.len() == MAX_PEERS {
                return Err(Denied);
            }
        }
        self.peers
            .entry(remote)
            .or_insert_with(|| Budget::new(now, PEER_INTERVAL * PEER_BURST))
            .reserve(now, PEER_INTERVAL, PEER_BURST, PEER_ACTIVE)
    }
}

/// Clones share rate and concurrency state. Keep the original across reconnects.
#[derive(Clone)]
pub struct Ingress(Arc<Mutex<State>>);

impl Default for Ingress {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(State {
            global: Budget::new(Instant::now(), GLOBAL_INTERVAL * GLOBAL_BURST),
            peers: HashMap::new(),
        })))
    }
}

impl Ingress {
    /// Never use a claimed payload key. No per-key state for unadmitted peers.
    pub fn begin(&self, remote: Key) -> Result<Attempt, Denied> {
        let mut state = self.0.lock().map_err(|_| Denied)?;
        let started = Instant::now();
        // An already-known TLS device cannot drain the global budget by
        // repeatedly exceeding its own limit or requesting nonexistent rooms.
        let mut global = state.global;
        global.reserve(started, GLOBAL_INTERVAL, GLOBAL_BURST, MAX_ACTIVE)?;
        let peer_reserved = state.peers.contains_key(&remote);
        if peer_reserved {
            state.reserve_peer(remote, started)?;
        }
        state.global = global;
        Ok(Attempt {
            ingress: self.clone(),
            remote,
            started,
            peer_reserved,
        })
    }
}

/// Exclusive global slot, released even on early return or async cancellation.
#[must_use]
pub struct Attempt {
    ingress: Ingress,
    remote: Key,
    started: Instant,
    peer_reserved: bool,
}

impl Drop for Attempt {
    fn drop(&mut self) {
        if let Ok(mut state) = self.ingress.0.lock() {
            state.global.active -= 1;
            if self.peer_reserved {
                // Active entries are never reclaimed.
                if let Some(b) = state.peers.get_mut(&self.remote) {
                    b.active -= 1;
                }
            }
        }
    }
}

impl Attempt {
    fn remaining(&self) -> Result<Duration, Denied> {
        let elapsed = Instant::now()
            .checked_duration_since(self.started)
            .ok_or(Denied)?;
        READ_TIMEOUT
            .checked_sub(elapsed)
            .filter(|d| !d.is_zero())
            .ok_or(Denied)
    }

    /// Authenticate against the current roster before allocating a body buffer.
    /// No lock is held during the trusted lookup or signature checks.
    pub fn admit<'a>(
        mut self,
        link: &Link,
        now: u64,
        lookup: impl FnOnce(&Link) -> Option<Roster<'a>>,
    ) -> Result<ReadPermit, Denied> {
        if self.remote != link.remote {
            return Err(Denied);
        }
        self.remaining()?;
        link.admit(now, lookup)?;
        if !self.peer_reserved {
            let mut state = self.ingress.0.lock().map_err(|_| Denied)?;
            state.reserve_peer(self.remote, Instant::now())?;
            self.peer_reserved = true;
        }
        self.remaining()?;
        Ok(ReadPermit {
            attempt: self,
            link: *link,
        })
    }
}

/// One bounded frame from exactly the admitted transport link.
#[must_use]
pub struct ReadPermit {
    attempt: Attempt,
    link: Link,
}

impl ReadPermit {
    /// Remaining monotonic I/O budget, including time already spent on admission.
    pub fn remaining(&self) -> Result<Duration, Denied> {
        self.attempt.remaining()
    }

    /// For a transactional receiver which **itself** verifies the exact bytes
    /// against current membership before any side effect. The outer Result
    /// covers the budget only; the callback's result must also be checked.
    pub fn accept_with<T>(
        self,
        bytes: &[u8],
        verify_and_commit: impl FnOnce(&Link) -> T,
    ) -> Result<T, Denied> {
        if bytes.is_empty() || bytes.len() > MAX_FRAME {
            return Err(Denied);
        }
        self.remaining()?;
        Ok(verify_and_commit(&self.link))
    }

    /// Revalidate at the end of the read. The caller still owns the transaction
    /// boundary and must not commit a stale snapshot.
    pub fn receive<'a>(
        self,
        bytes: &[u8],
        now: u64,
        lookup: impl FnOnce(&Link) -> Option<Roster<'a>>,
    ) -> Result<VerifiedEvent, Denied> {
        self.accept_with(bytes, |link| link.receive(bytes, now, lookup))?
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cap_active_attempts_and_forget_unverified_identities() {
        let gate = Ingress::default();
        let attempts: Vec<_> = (0..MAX_ACTIVE)
            .map(|i| gate.begin([i as u8; 32]).unwrap())
            .collect();
        assert!(gate.clone().begin([44; 32]).is_err());
        drop(attempts);
        let link = Link {
            local: [1; 32],
            remote: [2; 32],
            room_id: [3; 16],
            channel_id: [4; 16],
        };
        assert!(gate
            .begin([5; 32])
            .unwrap()
            .admit(&link, 1, |_| panic!())
            .is_err());
        assert!(gate
            .begin(link.remote)
            .unwrap()
            .admit(&link, 1, |_| None)
            .is_err());
        let state = gate.0.lock().unwrap();
        assert!(state.peers.is_empty());
        assert_eq!(state.global.active, 0);
    }

    #[test]
    fn saturated_peer_cannot_starve_another_or_buy_more_credit_on_cancel() {
        let gate = Ingress::default();
        let key = [1; 32];
        {
            let mut state = gate.0.lock().unwrap();
            state.reserve_peer(key, Instant::now()).unwrap();
            state.peers.get_mut(&key).unwrap().active -= 1;
        }
        let first = gate.begin(key).unwrap();
        let second = gate.begin(key).unwrap();
        for _ in 0..GLOBAL_BURST * 2 {
            assert!(gate.clone().begin(key).is_err());
        }
        assert!(gate.begin([2; 32]).is_ok());
        drop((first, second));
        let state = gate.0.lock().unwrap();
        assert_eq!(state.global.active, 0);
        assert_eq!(state.peers[&key].active, 0);
        assert!(state.peers[&key].credit < PEER_INTERVAL * PEER_BURST);
    }

    #[test]
    fn expiry_stops_work_without_waiting_for_wall_time() {
        let gate = Ingress::default();
        let mut attempt = gate.begin([1; 32]).unwrap();
        attempt.started -= READ_TIMEOUT;
        let read = ReadPermit {
            attempt,
            link: Link {
                local: [2; 32],
                remote: [1; 32],
                room_id: [3; 16],
                channel_id: [4; 16],
            },
        };
        assert!(read.remaining().is_err());
        assert!(read.accept_with(b"a", |_| panic!()).is_err());
        assert_eq!(gate.0.lock().unwrap().global.active, 0);
    }

    #[test]
    fn refill_is_monotonic_and_burst_is_bounded_after_idle() {
        let t = Instant::now();
        let mut b = Budget::new(t, Duration::ZERO);
        let take = |b: &mut Budget, at| {
            b.reserve(at, PEER_INTERVAL, PEER_BURST, PEER_ACTIVE)?;
            b.active -= 1;
            Ok::<_, Denied>(())
        };
        assert!(take(&mut b, t + PEER_INTERVAL / 2).is_err());
        take(&mut b, t + PEER_INTERVAL).unwrap();
        assert!(take(&mut b, t).is_err());
        assert!(take(&mut b, t + PEER_INTERVAL).is_err());
        for _ in 0..PEER_BURST {
            take(&mut b, t + IDLE).unwrap();
        }
        assert!(take(&mut b, t + IDLE).is_err());
    }

    #[test]
    fn reclaim_only_inactive_fully_refilled_entries() {
        let gate = Ingress::default();
        let mut state = gate.0.lock().unwrap();
        let t = Instant::now();
        for i in 0..MAX_PEERS {
            let key = [i as u8; 32];
            state.reserve_peer(key, t).unwrap();
            if i > 0 {
                state.peers.get_mut(&key).unwrap().active -= 1;
            }
        }
        assert!(state.reserve_peer([255; 32], t + IDLE / 2).is_err());
        assert_eq!(state.peers.len(), MAX_PEERS);
        state.reserve_peer([255; 32], t + IDLE).unwrap();
        assert_eq!(state.peers.len(), 2);
        assert_eq!(state.peers[&[0; 32]].active, 1);
    }
}
