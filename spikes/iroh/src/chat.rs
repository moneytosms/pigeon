use super::*;
use pigeon_core::{Event, MAX_TEXT};
use pigeon_net::{ACK_LEN, Link, MAX_FRAME, Roster as View, ingress::Ingress};
use pigeon_store::Receipt;
use tokio::{
    sync::mpsc,
    task::JoinHandle,
    time::{Instant, sleep, timeout_at},
};

const OUTBOX: usize = 8;
const INBOX: usize = 32;
const ATTEMPTS: [u64; 3] = [0, 100, 350];
const RETRY_BUDGET: Duration = Duration::from_secs(8);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delivery {
    /// The peer signed a session commit. It may be memory-only; not a read receipt.
    Delivered,
    /// Still pending in this temporary room. Never implies non-delivery.
    Queued,
}
pub(super) fn view<'a>(
    roster: &'a Roster,
    room: &'a Room,
    local: Id,
    peer: Id,
) -> Option<View<'a>> {
    Some(View {
        room,
        local_lease: roster.lease(local)?,
        remote_lease: roster.lease(peer)?,
    })
}
/// The interactive profile is intentionally narrower than the signed codec.
pub const MAX_MESSAGE_BYTES: usize = 4096;
pub const MAX_MESSAGE_LINES: usize = 16;
const _: () = assert!(MAX_MESSAGE_BYTES <= MAX_TEXT);

/// Validate the exact text to be signed or displayed. LF is the only allowed
/// line separator; count even trailing empty lines. Do not trim, normalize or
/// split emoji sequences. Rust strings already exclude unpaired surrogates.
pub fn valid_message(body: &str) -> bool {
    if body.len() > MAX_MESSAGE_BYTES || body.trim().is_empty() {
        return false;
    }
    let mut lines = 1;
    for c in body.chars() {
        if c == '\n' {
            lines += 1;
            if lines > MAX_MESSAGE_LINES {
                return false;
            }
        } else if c.is_control()
            || matches!(c,
                '\u{061c}' | '\u{200e}' | '\u{200f}' |
                '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
            )
        {
            return false;
        }
    }
    true
}

struct Inbox {
    data: Shared,
    local: Id,
    peer: Peer,
    room: Room,
    key: SigningKey,
    gate: Ingress,
    messages: mpsc::Sender<String>,
    #[cfg(test)]
    drop_ack: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl Inbox {
    async fn run(mut self, ep: Endpoint, until: Instant) {
        // One handler at a time. A failed handshake or a stalled reader
        // releases the slot; an expired room permanently closes the endpoint.
        while Instant::now() < until && now().is_ok_and(|t| t < self.room.expires_at) {
            let result = timeout_at(until, async {
                let (conn, _) = accept(&ep, CHAT).await?;
                bounded(IO, self.handle(&ep, conn)).await
            })
            .await;
            if matches!(result, Err(_) | Ok(Err(Error::Closed))) {
                break;
            }
            if result.is_ok_and(|r| r.is_err()) {
                sleep(Duration::from_millis(20)).await;
            }
        }
        ep.close().await;
    }
    async fn handle(&mut self, ep: &Endpoint, conn: Connection) -> Result<()> {
        let remote = *conn.remote_id().as_bytes();
        if remote != self.peer.endpoint {
            return Err(Error::Denied);
        }
        let link = Link {
            local: *ep.id().as_bytes(),
            remote,
            room_id: self.room.room_id,
            channel_id: CHANNEL,
        };
        let attempt = self.gate.begin(remote).map_err(|_| Error::Full)?;
        let roster = self.data.lock()?.db.roster(self.room.room_id, now()?)?;
        let permit = attempt
            .admit(&link, now()?, |_| {
                view(&roster, &self.room, self.local, self.peer.member)
            })
            .map_err(|_| Error::Denied)?;
        let (mut send, mut recv) = conn.accept_bi().await.map_err(|_| Error::Offline)?;
        let bytes = recv
            .read_to_end(MAX_FRAME)
            .await
            .map_err(|_| Error::Invalid)?;
        let event = link
            .receive(&bytes, now()?, |_| {
                view(&roster, &self.room, self.local, self.peer.member)
            })
            .map_err(|_| Error::Denied)?;
        let e = event.event();
        if !valid_message(&e.body)
            || e.lamport > 50_000
            || e.author_seq > 50_000
            || e.reply_to.is_some()
        {
            return Err(Error::Invalid);
        }
        // Back-pressure before commit. An acknowledged event can't disappear
        // because the interactive consumer was too slow to read its channel.
        let slot = self.messages.try_reserve().map_err(|_| Error::Full)?;
        let (receipt, ack) = permit
            .accept_with(&bytes, |scope| {
                self.data
                    .lock()?
                    .db
                    .receive_and_ack(scope, &bytes, &self.key, now()?)
                    .map_err(Error::from)
            })
            .map_err(|_| Error::Timeout)??;
        if receipt == Receipt::Inserted {
            slot.send(e.body.clone());
        }
        #[cfg(test)]
        if self
            .drop_ack
            .swap(false, std::sync::atomic::Ordering::SeqCst)
        {
            conn.close(0u32.into(), b"");
            return Ok(());
        }
        send.write_all(&ack).await.map_err(|_| Error::Offline)?;
        send.finish().map_err(|_| Error::Offline)?;
        conn.closed().await;
        Ok(())
    }
}

pub struct Chat {
    device: Device,
    peer: Peer,
    room: Room,
    data: Shared,
    incoming: mpsc::Receiver<String>,
    task: JoinHandle<()>,
    seq: u64,
    deadline: Instant,
    closed: bool,
    #[cfg(test)]
    pub(super) drop_ack: std::sync::Arc<std::sync::atomic::AtomicBool>,
}
impl Drop for Chat {
    fn drop(&mut self) {
        self.task.abort();
    }
}
impl Chat {
    pub(super) fn start(device: Device, peer: Peer, room: Room, data: Scratch) -> Result<Self> {
        let seconds = room.expires_at.checked_sub(now()?).ok_or(Error::Expired)?;
        if !(1..=SESSION_SECS).contains(&seconds) {
            return Err(Error::Expired);
        }
        let deadline = Instant::now() + Duration::from_secs(seconds);
        let (messages, incoming) = mpsc::channel(INBOX);
        #[cfg(test)]
        let drop_ack = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let data = Shared(Arc::new(std::sync::Mutex::new(data)));
        let inbox = Inbox {
            data: data.clone(),
            local: device.member,
            peer,
            room,
            key: device.key.clone(),
            gate: Ingress::default(),
            messages,
            #[cfg(test)]
            drop_ack: drop_ack.clone(),
        };
        let task = tokio::spawn(inbox.run(device.ep.clone(), deadline));
        Ok(Self {
            device,
            peer,
            room,
            data,
            incoming,
            task,
            seq: 0,
            deadline,
            closed: false,
            #[cfg(test)]
            drop_ack,
        })
    }
    #[cfg(test)]
    pub(super) fn volatile(&self) -> bool {
        self.data.lock().unwrap().dir.is_none()
    }
    #[cfg(test)]
    pub(super) fn no_ip_route(&self) -> bool {
        self.peer.port == 0 && self.device.ep.bound_sockets().is_empty()
    }
    pub fn relay_only(&self) -> bool {
        self.device.ep.route.is_some()
    }
    pub fn expires_at(&self) -> u64 {
        self.room.expires_at
    }
    fn live(&self) -> Result<()> {
        if now()? >= self.expires_at() || Instant::now() >= self.deadline {
            return Err(Error::Expired);
        }
        if self.closed || self.task.is_finished() {
            return Err(Error::Closed);
        }
        Ok(())
    }
    pub async fn receive(&mut self) -> Result<String> {
        self.live()?;
        let next = timeout_at(self.deadline, self.incoming.recv())
            .await
            .map_err(|_| Error::Expired)?;
        self.live()?;
        next.ok_or(Error::Closed)
    }
    pub fn pending(&self) -> Result<usize> {
        self.live()?;
        Ok(self
            .data
            .lock()?
            .db
            .pending(self.room.room_id, self.peer.member, OUTBOX, now()?)?
            .len())
    }
    pub async fn send(&mut self, body: &str) -> Result<Delivery> {
        self.live()?;
        if !valid_message(body) {
            return Err(Error::Invalid);
        }
        let waiting = self.pending()?;
        if waiting >= OUTBOX {
            return Err(Error::Full);
        }
        let room = self.room.room_id;
        let roster = self.data.lock()?.db.roster(room, now()?)?;
        let lease = roster.lease(self.device.member).ok_or(Error::Denied)?;
        let lamport = self
            .data
            .lock()?
            .db
            .recent(room, CHANNEL, 1, now()?)?
            .last()
            .map_or(1, |m| m.lamport.saturating_add(1));
        if lamport > 50_000 {
            return Err(Error::Full);
        }
        let event = Event {
            room_id: room,
            channel_id: CHANNEL,
            author_id: self.device.member,
            device: self.device.device(),
            event_id: random()?,
            author_seq: self.seq + 1,
            lamport,
            epoch: self.room.epoch,
            created_at: now()?,
            body: body.to_owned(),
            reply_to: None,
        };
        let signed = self
            .room
            .seal(lease, &self.device.key, event, now()?)
            .map_err(|_| Error::Denied)?;
        if self
            .data
            .lock()?
            .db
            .enqueue(&signed, &[self.peer.member], now()?)?
            != Receipt::Inserted
        {
            return Err(Error::Storage);
        }
        self.seq += 1;
        if waiting > 0 {
            return Ok(Delivery::Queued);
        }
        Ok(if self.retry().await? == 1 {
            Delivery::Delivered
        } else {
            Delivery::Queued
        })
    }

    /// Head of line only. Never silently re-sign, bypass or discard an event.
    /// One invocation has an overall deadline, even if all eight rows are due.
    pub async fn retry(&mut self) -> Result<usize> {
        self.live()?;
        let until = self.deadline.min(Instant::now() + RETRY_BUDGET);
        let mut settled = 0;
        while settled < OUTBOX && Instant::now() < until {
            self.live()?;
            let entry = self
                .data
                .lock()?
                .db
                .pending(self.room.room_id, self.peer.member, 1, now()?)?
                .pop();
            let Some(entry) = entry else {
                break;
            };
            let mut confirmed = false;
            for delay in ATTEMPTS {
                if Instant::now() + Duration::from_millis(delay) >= until {
                    break;
                }
                if delay != 0 {
                    sleep(Duration::from_millis(delay)).await;
                }
                let stop = until.min(Instant::now() + IO);
                match timeout_at(stop, self.transmit(&entry.wire)).await {
                    Ok(Ok(())) => {
                        confirmed = true;
                        break;
                    }
                    Err(_) | Ok(Err(Error::Offline | Error::Timeout)) => continue,
                    Ok(Err(other)) => return Err(other),
                }
            }
            if !confirmed {
                break;
            }
            settled += 1;
        }
        self.live()?;
        Ok(settled)
    }
    async fn transmit(&mut self, wire: &[u8]) -> Result<()> {
        self.live()?;
        let conn = self.peer.dial(&self.device.ep, CHAT).await?;
        let link = Link {
            local: self.device.device(),
            remote: *conn.remote_id().as_bytes(),
            room_id: self.room.room_id,
            channel_id: CHANNEL,
        };
        let (mut send, mut recv) = conn.open_bi().await.map_err(|_| Error::Offline)?;
        // Do not rely on admission at enqueue time or before an awaited dial.
        self.live()?;
        let roster = self.data.lock()?.db.roster(self.room.room_id, now()?)?;
        link.outbound(wire, now()?, |_| {
            view(&roster, &self.room, self.device.member, self.peer.member)
        })
        .map_err(|_| Error::Denied)?;
        send.write_all(wire).await.map_err(|_| Error::Offline)?;
        send.finish().map_err(|_| Error::Offline)?;
        let ack = recv
            .read_to_end(ACK_LEN)
            .await
            .map_err(|_| Error::Offline)?;
        conn.close(0u32.into(), b"");
        self.live()?;
        if ack.is_empty() {
            return Err(Error::Offline);
        }
        if !self.data.lock()?.db.apply_ack(&link, wire, &ack, now()?)? {
            return Err(Error::Denied);
        }
        Ok(())
    }
    /// The owner stops local admission and invalidates the other device's
    /// lease. This does not remotely erase history on a partitioned peer.
    pub fn revoke(&mut self) -> Result<()> {
        self.live()?;
        if self.device.member != self.room.owner_id {
            return Err(Error::Denied);
        }
        let roster = self.data.lock()?.db.roster(self.room.room_id, now()?)?;
        let reduced = roster.revoke(self.peer.member, &self.device.key, now()?)?;
        self.data.lock()?.db.install_roster(&reduced, now()?)?;
        self.closed = true;
        self.task.abort();
        Ok(())
    }
    pub async fn close(mut self) {
        self.closed = true;
        self.task.abort();
        let _ = (&mut self.task).await;
        let _ = timeout(IO, self.device.ep.close()).await;
    }
}

#[cfg(test)]
impl Chat {
    pub(super) fn expire_for_test(&mut self) {
        self.deadline = Instant::now();
    }
}
