//! Explain why a local provider cannot run. No scans, commands, credentials,
//! file paths or model-supplied settings. This is not a capability token.
//! Even an installed CLI that reports a login and claims isolation is blocked.
//! See docs/providers.md for what a future verifier would have to establish.

use crate::{Binding, Id};
use std::time::{Duration, Instant};

const REVIEW_LIFETIME: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provider {
    Codex,
    ClaudeCode,
    Antigravity,
    OpenCode,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Capability {
    Representative,
    SessionMetadata,
    IsolatedConsultation,
    Unknown,
}

/// From the trusted local daemon, never from a room event. Bump revision for
/// any change in executable, version, configuration, account or permissions.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Scope {
    pub owner: Id,
    pub binding: Binding,
    pub project: Id,
    pub provider: Provider,
    pub capability: Capability,
    pub revision: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Observation {
    #[default]
    NotChecked,
    NotInstalled,
    UnknownVersion,
    AuthUnknown,
    SignInRequired,
    LoginReported,
    ContainmentFailed,
}

/// Closed set of *blocking* reasons. No success case, even for a reviewed scope.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Blocker {
    InvalidScope,
    UnsupportedProvider,
    UnsupportedCapability,
    UnsupportedPlatform,
    NotChecked,
    NotInstalled,
    UnknownVersion,
    AuthUnknown,
    SignInRequired,
    ContainmentFailed,
    ContainmentUnverified,
}

impl Scope {
    fn invalid(self) -> Option<Blocker> {
        if [
            self.owner,
            self.project,
            self.binding.room,
            self.binding.channel,
        ]
        .contains(&[0; 16])
            || self.binding.epoch == 0
            || self.binding.epoch >= i64::MAX as u64
            || self.revision == 0
        {
            Some(Blocker::InvalidScope)
        } else if self.provider == Provider::Unknown {
            Some(Blocker::UnsupportedProvider)
        } else if self.capability == Capability::Unknown {
            Some(Blocker::UnsupportedCapability)
        } else if !cfg!(any(target_os = "linux", target_os = "macos")) {
            Some(Blocker::UnsupportedPlatform)
        } else {
            None
        }
    }
}

/// A local acknowledgement of a review prompt, not permission to start a CLI,
/// access a worker or send data. Private fields, no Clone or serialization.
/// Drop on pause, restart, expiry or any change to the reviewed settings.
#[must_use]
pub struct LocalReview {
    scope: Scope,
    observed: Observation,
    at: Instant,
}

impl LocalReview {
    /// Call only for an explicit foreground owner action on these exact facts.
    pub fn record(scope: Scope, observed: Observation) -> Result<Self, Blocker> {
        if let Some(reason) = scope.invalid() {
            return Err(reason);
        }
        Ok(Self {
            scope,
            observed,
            at: Instant::now(),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReviewStatus {
    Missing,
    Changed,
    Expired,
    Reviewed,
}

/// For local display only. A reviewed request is still blocked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Status {
    pub blocker: Blocker,
    pub review: ReviewStatus,
}

/// Consume a single local review. Never deserialize a review or observation
/// from a peer. Report the current blocker even without an owner response.
pub fn status(scope: Scope, observed: Observation, review: Option<LocalReview>) -> Status {
    evaluate(scope, observed, review, Instant::now())
}

fn evaluate(
    scope: Scope,
    observed: Observation,
    review: Option<LocalReview>,
    now: Instant,
) -> Status {
    let review = match review {
        None => ReviewStatus::Missing,
        Some(r) if r.scope != scope || r.observed != observed => ReviewStatus::Changed,
        Some(r)
            if now
                .checked_duration_since(r.at)
                .is_some_and(|age| age < REVIEW_LIFETIME) =>
        {
            ReviewStatus::Reviewed
        }
        Some(_) => ReviewStatus::Expired,
    };
    let blocker = scope.invalid().unwrap_or(match observed {
        Observation::NotChecked => Blocker::NotChecked,
        Observation::NotInstalled => Blocker::NotInstalled,
        Observation::UnknownVersion => Blocker::UnknownVersion,
        Observation::AuthUnknown => Blocker::AuthUnknown,
        Observation::SignInRequired => Blocker::SignInRequired,
        Observation::LoginReported => Blocker::ContainmentUnverified,
        Observation::ContainmentFailed => Blocker::ContainmentFailed,
    });
    Status { blocker, review }
}

#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
mod tests {
    use super::*;

    #[test]
    fn exclusive_expiry_and_backwards_time() {
        let scope = Scope {
            owner: [1; 16],
            project: [2; 16],
            binding: Binding {
                room: [3; 16],
                channel: [4; 16],
                epoch: 1,
            },
            provider: Provider::Codex,
            capability: Capability::SessionMetadata,
            revision: 1,
        };
        let observed = Observation::LoginReported;
        let now = Instant::now();
        let at = now + Duration::from_secs(1);
        for (clock, expected) in [
            (now, ReviewStatus::Expired),
            (
                at + REVIEW_LIFETIME - Duration::from_nanos(1),
                ReviewStatus::Reviewed,
            ),
            (at + REVIEW_LIFETIME, ReviewStatus::Expired),
        ] {
            let review = LocalReview {
                scope,
                observed,
                at,
            };
            let status = evaluate(scope, observed, Some(review), clock);
            assert_eq!(status.review, expected);
            assert_eq!(status.blocker, Blocker::ContainmentUnverified);
        }
    }
}
