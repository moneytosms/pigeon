//! Offline compatibility only. No socket, OS vault, credentials or relay.
#![forbid(unsafe_code)]

#[path = "../../../crates/identity/src/tests/vector.rs"]
mod vector;

use iroh::SecretKey;
use pigeon_core::{Lease, Role, Room, SigningKey};

#[test]
fn published_transport_vector_matches_iroh_and_signed_membership() {
    // Same published public pin checked independently by pigeon-identity.
    let transport = SecretKey::from_bytes(&vector::DEVICE_SEED).public();
    assert_eq!(transport.as_bytes(), &vector::DEVICE_PUBLIC);
    let host = SigningKey::from_bytes(&vector::SIGN_SEED);
    assert_eq!(host.verifying_key().to_bytes(), vector::SIGN_PUBLIC);
    let room = Room {
        room_id: [1; 16],
        owner_id: [2; 16],
        owner_key: vector::SIGN_PUBLIC,
        epoch: 1,
        expires_at: 100,
    };
    let lease = Lease {
        room_id: room.room_id,
        author_id: room.owner_id,
        device: vector::DEVICE_PUBLIC,
        signing_key: vector::SIGN_PUBLIC,
        role: Role::Owner,
        epoch: 1,
        issued_at: 1,
        expires_at: 90,
    };
    let signed = room.issue(lease, &host, 1).unwrap();
    assert_eq!(
        room.verify_lease(&signed, *transport.as_bytes(), 2),
        Ok(lease)
    );
    // The signer is a valid Ed25519 key, but never this transport identity.
    let swapped = SecretKey::from_bytes(&vector::SIGN_SEED).public();
    assert!(room.verify_lease(&signed, *swapped.as_bytes(), 2).is_err());
    assert!(
        Room {
            owner_id: [3; 16],
            ..room
        }
        .verify_lease(&signed, *transport.as_bytes(), 2)
        .is_err()
    );
}
