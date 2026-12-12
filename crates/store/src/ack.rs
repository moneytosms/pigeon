//! A receipt only attests to a commit on a cooperating peer. It cannot
//! prove that an untrusted peer kept a copy, read it, or ran a model.
use super::{live, roster, Error, Id, Result, Store};
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use pigeon_core::{Key, VerifiedEvent, VERSION};
use pigeon_net::{Link, Roster as NetRoster, ACK_LEN, MAX_FRAME};
use rusqlite::{params, Connection, TransactionBehavior};
use sha2::{Digest, Sha256};

enum Direction {
    Incoming,
    Outgoing,
}

// Reconstruct the *entire* canonical prefix from authenticated local state.
// No ACK field, including peer identity, selects a database row or public key.
struct Bound {
    event: VerifiedEvent,
    receiver: Id,
    key: Key,
    prefix: Vec<u8>,
}

fn bind(
    db: &Connection,
    link: &Link,
    wire: &[u8],
    now: u64,
    direction: Direction,
) -> Result<Bound> {
    if wire.is_empty() || wire.len() > MAX_FRAME {
        return Err(Error::Invalid);
    }
    let roster = roster::load_active(db, link.room_id, now)?.ok_or(Error::Unavailable)?;
    let room = roster.room();
    let member = |device| {
        roster
            .members()
            .iter()
            .find(|m| m.device == device)
            .ok_or(Error::Unavailable)
    };
    let local = member(link.local)?;
    let remote = member(link.remote)?;
    let lookup = |_: &Link| {
        Some(NetRoster {
            room: &room,
            local_lease: roster.lease(local.member)?,
            remote_lease: roster.lease(remote.member)?,
        })
    };
    let (event, recipient) = match direction {
        Direction::Incoming => (link.receive(wire, now, lookup), local),
        Direction::Outgoing => (link.outbound(wire, now, lookup), remote),
    };
    let event = event.map_err(|_| Error::Invalid)?;
    let lease = roster.lease(recipient.member).ok_or(Error::Unavailable)?;
    let e = event.event();
    let receiver_lease = room
        .verify_lease(lease, recipient.device, now)
        .map_err(|_| Error::Invalid)?;
    if e.created_at < receiver_lease.issued_at {
        return Err(Error::Unavailable);
    }
    let mut prefix = Vec::with_capacity(ACK_LEN);
    prefix.extend_from_slice(b"PGACK01\0");
    prefix.push(VERSION);
    prefix.extend(e.room_id);
    prefix.extend(e.channel_id);
    prefix.extend(e.event_id);
    prefix.extend(e.author_id);
    prefix.extend(recipient.member);
    prefix.extend(e.epoch.to_be_bytes());
    prefix.extend(e.device);
    prefix.extend(recipient.device);
    prefix.extend(Sha256::digest(wire));
    prefix.extend(Sha256::digest(lease));
    debug_assert_eq!(prefix.len() + Signature::BYTE_SIZE, ACK_LEN);
    Ok(Bound {
        event,
        receiver: recipient.member,
        key: recipient.signing,
        prefix,
    })
}

impl Store {
    /// Read one bounded human frame from the authenticated connection. A
    /// duplicate is receipted again only for the identical signed bytes.
    /// A failed commit, absent roster or wrong signing key emits nothing.
    pub fn receive_and_ack(
        &mut self,
        link: &Link,
        wire: &[u8],
        signer: &SigningKey,
        now: u64,
    ) -> Result<(super::Receipt, Vec<u8>)> {
        if wire.is_empty() || wire.len() > MAX_FRAME {
            return Err(Error::Invalid);
        }
        // Acquire the write reservation before reading either lease. A second
        // handle cannot replace this roster between binding and persistence.
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut bound = bind(&tx, link, wire, now, Direction::Incoming)?;
        if signer.verifying_key().to_bytes() != bound.key {
            return Err(Error::Invalid);
        }
        let entry = super::Entry::verified(&bound.event, wire);
        let receipt = Self::write_and_commit(tx, entry, &[], now)?;
        // Signing is intentionally outside the successfully committed transaction.
        let signature = signer.sign(&bound.prefix);
        bound.prefix.extend(signature.to_bytes());
        Ok((receipt, bound.prefix))
    }

    /// Use the original outgoing frame, not an ID copied from the response.
    /// Returns true only when a pending per-peer delivery was removed. A
    /// valid duplicate has no effect. Never clear an outbox on stream FIN.
    pub fn apply_ack(&mut self, link: &Link, wire: &[u8], ack: &[u8], now: u64) -> Result<bool> {
        if ack.len() != ACK_LEN || wire.is_empty() || wire.len() > MAX_FRAME {
            return Err(Error::Invalid);
        }
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        live(&tx, link.room_id, now)?;
        let bound = bind(&tx, link, wire, now, Direction::Outgoing)?;
        let (prefix, signature) = ack.split_at(ACK_LEN - Signature::BYTE_SIZE);
        if prefix != bound.prefix {
            return Err(Error::Invalid);
        }
        let key = VerifyingKey::from_bytes(&bound.key).map_err(|_| Error::Invalid)?;
        let signature = Signature::from_slice(signature).map_err(|_| Error::Invalid)?;
        key.verify_strict(prefix, &signature)
            .map_err(|_| Error::Invalid)?;
        // A second, correctly signed message with the same event ID must
        // not settle the actual queued message. Compare the complete frame.
        let e = bound.event.event();
        let changed = tx.execute(
            "DELETE FROM deliveries WHERE room=?1 AND peer=?2 AND event=?3
             AND EXISTS (SELECT 1 FROM messages WHERE room=?1 AND event=?3 AND wire=?4)",
            params![e.room_id, bound.receiver, e.event_id, wire],
        )?;
        if changed == 1 {
            roster::observe(&tx, e.room_id, now)?;
        }
        tx.commit()?;
        Ok(changed == 1)
    }
}
