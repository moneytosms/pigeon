use pigeon_policy::*;
use Wake::DirectMentions as On;

const OWNER: Id = [1; 16];
const HERE: Binding = Binding {
    room: [2; 16],
    channel: [3; 16],
    epoch: 1,
};
const THERE: Binding = Binding {
    channel: [9; 16],
    ..HERE
};
fn mention(n: u8) -> Mention {
    Mention {
        event: [n; 16],
        binding: HERE,
        author: [4; 16],
        origin: Origin::Human,
        delivery: Delivery::FirstLive,
        address: Address::Direct(OWNER),
        created_at: 100,
    }
}

#[test]
fn only_live_scoped_human_chip() {
    let mut s = Scheduler::new(OWNER);
    let m = mention(8);
    assert_eq!(
        s.admit(HERE, Wake::default(), m, 100),
        Err(Denied::Disabled)
    );
    for bad in [
        Mention {
            binding: THERE,
            ..m
        },
        Mention {
            binding: Binding { epoch: 2, ..HERE },
            ..m
        },
        Mention {
            binding: Binding {
                room: [99; 16],
                ..HERE
            },
            ..m
        },
        Mention { author: OWNER, ..m },
        Mention {
            origin: Origin::Pigeon,
            ..m
        },
        Mention {
            origin: Origin::System,
            ..m
        },
        Mention {
            address: Address::Inert,
            ..m
        },
        Mention {
            address: Address::Direct([5; 16]),
            ..m
        },
        Mention {
            delivery: Delivery::Replay,
            ..m
        },
        Mention {
            delivery: Delivery::Backfill,
            ..m
        },
        Mention {
            created_at: 101,
            ..m
        },
    ] {
        assert!(s.admit(HERE, On, bad, 100).is_err());
    }
    s.admit(HERE, On, m, 100).unwrap();
    assert_eq!(s.admit(HERE, On, m, 100), Err(Denied::Duplicate));
    assert_eq!(s.admit(HERE, On, mention(9), 100), Err(Denied::Busy));
    s.finish(HERE, On, m.event, 101).unwrap();
    assert!(s.finish(HERE, On, m.event, 101).is_err());
    assert!(s.admit(HERE, On, m, 101).is_err());
}

#[test]
fn age_overflow_and_clock_rollback() {
    let mut s = Scheduler::new(OWNER);
    let m = mention(8);
    assert_eq!(s.admit(HERE, On, m, 1000), Err(Denied::Expired));
    let almost = Mention {
        created_at: 101,
        ..m
    };
    s.admit(HERE, On, almost, 1000).unwrap();
    assert!(s.finish(HERE, On, m.event, 1001).is_err());
    let later = Mention {
        created_at: 1002,
        ..mention(9)
    };
    s.admit(HERE, On, later, 1002).unwrap();
    assert_eq!(s.finish(HERE, On, later.event, 1001), Err(Denied::Clock));
    assert!(s.finish(HERE, On, later.event, 1003).is_err());
    assert_eq!(
        s.admit(
            HERE,
            On,
            Mention {
                created_at: u64::MAX,
                ..m
            },
            u64::MAX
        ),
        Err(Denied::Clock)
    );
}

#[test]
fn timeout_and_revocation() {
    let mut s = Scheduler::new(OWNER);
    let m = mention(8);
    s.admit(HERE, On, m, 100).unwrap();
    let other = mention(9);
    s.admit(HERE, On, other, 190).unwrap();
    assert!(s.finish(HERE, On, m.event, 191).is_err());
    assert_eq!(
        s.finish(HERE, Wake::Off, other.event, 191),
        Err(Denied::Disabled)
    );
    s.admit(HERE, On, mention(10), 192).unwrap();
    assert_eq!(s.finish(THERE, On, [10; 16], 193), Err(Denied::WrongScope));
    assert!(s.finish(HERE, On, [10; 16], 193).is_err());
}

#[test]
fn cancellation_does_not_refund_and_switching_channels_does_not_reset() {
    let mut s = Scheduler::new(OWNER);
    for i in 1..=30 {
        s.admit(HERE, On, mention(i), 100).unwrap();
        s.cancel();
    }
    let m = Mention {
        binding: THERE,
        created_at: 3699,
        ..mention(31)
    };
    assert_eq!(s.admit(THERE, On, m, 3699), Err(Denied::RateLimited));
    s.admit(THERE, On, m, 3700).unwrap();
}

#[test]
fn no_provider_or_sharing() {
    assert_eq!(authorize_provider(), Err(Denied::NoContainment));
    let r = Receipt {
        source: Source::RecordedSession,
        observed_at: 10,
    };
    let grant = (HERE, [6; 16]);
    for audience in [Audience::Provider, Audience::Room] {
        assert!(disclose(Some(grant), grant, audience, r, 10).is_err());
    }
    let local = Audience::LocalOwner;
    for g in [None, Some((THERE, [6; 16])), Some((HERE, [7; 16]))] {
        assert!(disclose(g, grant, local, r, 10).is_err());
    }
    assert!(disclose(Some(grant), grant, local, r, 9).is_err());
    assert_eq!(disclose(Some(grant), grant, local, r, 10), Ok(r));
}
