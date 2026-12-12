use pigeon_policy::{authorize_provider, readiness::*, Binding, Denied};

const SCOPE: Scope = Scope {
    owner: [1; 16],
    binding: Binding {
        room: [2; 16],
        channel: [3; 16],
        epoch: 4,
    },
    project: [5; 16],
    provider: Provider::Codex,
    capability: Capability::Representative,
    revision: 1,
};

#[test]
fn unknown_or_empty_scope_is_never_reviewable() {
    let observed = Observation::LoginReported;
    for (scope, expected) in [
        (
            Scope {
                owner: [0; 16],
                ..SCOPE
            },
            Blocker::InvalidScope,
        ),
        (
            Scope {
                revision: 0,
                ..SCOPE
            },
            Blocker::InvalidScope,
        ),
        (
            Scope {
                binding: Binding {
                    epoch: 0,
                    ..SCOPE.binding
                },
                ..SCOPE
            },
            Blocker::InvalidScope,
        ),
        (
            Scope {
                provider: Provider::Unknown,
                ..SCOPE
            },
            Blocker::UnsupportedProvider,
        ),
        (
            Scope {
                capability: Capability::Unknown,
                ..SCOPE
            },
            Blocker::UnsupportedCapability,
        ),
    ] {
        assert_eq!(status(scope, observed, None).blocker, expected);
        assert!(matches!(LocalReview::record(scope, observed), Err(e) if e == expected));
    }
    assert_eq!(authorize_provider(), Err(Denied::NoContainment));
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn no_report_or_local_consent_activates_a_provider() {
    for provider in [
        Provider::Codex,
        Provider::ClaudeCode,
        Provider::Antigravity,
        Provider::OpenCode,
    ] {
        for capability in [
            Capability::Representative,
            Capability::SessionMetadata,
            Capability::IsolatedConsultation,
        ] {
            let scope = Scope {
                provider,
                capability,
                ..SCOPE
            };
            for (observed, blocker) in [
                (Observation::default(), Blocker::NotChecked),
                (Observation::NotInstalled, Blocker::NotInstalled),
                (Observation::UnknownVersion, Blocker::UnknownVersion),
                (Observation::AuthUnknown, Blocker::AuthUnknown),
                (Observation::SignInRequired, Blocker::SignInRequired),
                (Observation::LoginReported, Blocker::ContainmentUnverified),
                (Observation::ContainmentFailed, Blocker::ContainmentFailed),
            ] {
                assert_eq!(
                    status(scope, observed, None),
                    Status {
                        blocker,
                        review: ReviewStatus::Missing
                    }
                );
                let review = LocalReview::record(scope, observed).unwrap();
                assert_eq!(
                    status(scope, observed, Some(review)),
                    Status {
                        blocker,
                        review: ReviewStatus::Reviewed
                    }
                );
                assert_eq!(authorize_provider(), Err(Denied::NoContainment));
            }
        }
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn review_is_scoped_to_exact_local_facts() {
    let observed = Observation::LoginReported;
    let review = || Some(LocalReview::record(SCOPE, observed).unwrap());
    let change_binding = |binding| Scope { binding, ..SCOPE };
    for scope in [
        Scope {
            owner: [6; 16],
            ..SCOPE
        },
        Scope {
            project: [6; 16],
            ..SCOPE
        },
        change_binding(Binding {
            room: [6; 16],
            ..SCOPE.binding
        }),
        change_binding(Binding {
            channel: [6; 16],
            ..SCOPE.binding
        }),
        change_binding(Binding {
            epoch: 5,
            ..SCOPE.binding
        }),
        Scope {
            provider: Provider::ClaudeCode,
            ..SCOPE
        },
        Scope {
            capability: Capability::IsolatedConsultation,
            ..SCOPE
        },
        Scope {
            revision: 2,
            ..SCOPE
        },
    ] {
        assert_eq!(
            status(scope, observed, review()).review,
            ReviewStatus::Changed
        );
    }
    assert_eq!(
        status(SCOPE, Observation::SignInRequired, review()).review,
        ReviewStatus::Changed
    );
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
#[test]
fn unsupported_platform_stays_off() {
    assert_eq!(
        status(SCOPE, Observation::LoginReported, None).blocker,
        Blocker::UnsupportedPlatform
    );
    assert!(LocalReview::record(SCOPE, Observation::LoginReported).is_err());
}
