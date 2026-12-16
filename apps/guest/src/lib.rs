//! Relay-only, non-hosting participant. No account, daemon, or provider access.
#![forbid(unsafe_code)]
use iroh::{
    Endpoint, EndpointAddr, EndpointId, RelayMode, SecretKey, TransportAddr,
    endpoint::{
        ConnectError, ConnectingError, Connection, ConnectionError, TransportErrorCode, presets,
    },
};
use n0_future::time::timeout;
use pigeon_room_wire::*;
use std::time::Duration;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub struct Guest {
    invite: Invite,
    name: String,
    signer: SigningKey,
    me: String,
    peer: EndpointId,
    ep: Option<Endpoint>,
    conn: Option<Connection>,
    /// The host's relays in try order: its own list from the invite, or the
    /// built-ins when the invite names none. Never anything else.
    relays: Vec<String>,
    relay: usize,
    after: u64,
    /// Version of the host-signed channel list already received.
    channels: u64,
    open: bool,
    pending: Option<Signed>,
}

#[wasm_bindgen]
impl Guest {
    #[wasm_bindgen(constructor)]
    pub fn new(link: &str, name: String, seed: &[u8]) -> Result<Guest, JsValue> {
        let invite = Invite::check(link).map_err(|e| match e {
            InviteError::NeedsUpdate => {
                "This invitation needs a newer Pigeon. Refresh this page to get the latest version."
            }
            InviteError::Invalid => "Invalid or incomplete invitation.",
        })?;
        if invite.expired((js_sys::Date::now() / 1000.) as u64) {
            return Err("This invitation has expired. Ask the host for a new link.".into());
        }
        let peer = EndpointId::from_bytes(&key(&invite.host).ok_or("Invalid host.")?)
            .map_err(|_| "Invalid host.")?;
        let relays = invite.candidates();
        if !valid_name(&name) {
            return Err("Choose a name with 1 to 40 visible characters.".into());
        }
        let signer =
            SigningKey::from_bytes(seed.try_into().map_err(|_| "Invalid browser identity.")?);
        let me = hex(&signer.verifying_key().to_bytes());
        Ok(Self {
            invite,
            name,
            signer,
            me,
            peer,
            ep: None,
            conn: None,
            relays,
            relay: 0,
            after: 0,
            channels: 0,
            open: false,
            pending: None,
        })
    }
    pub fn id(&self) -> String {
        self.me.clone()
    }
    /// Quiescent callers may queue a single human message. Never accept an
    /// author, event type or reply grant from JavaScript.
    pub fn enqueue(&mut self, text: String, target: Option<String>) -> Result<(), JsValue> {
        if !self.open || self.pending.is_some() {
            return Err("Wait for the room to reconnect.".into());
        }
        let mut id = [0; 16];
        getrandom::fill(&mut id).map_err(|_| "Cannot create a message ID.")?;
        let message = Message {
            room: self.invite.room.clone(),
            id: hex(&id),
            author: self.me.clone(),
            name: self.name.clone(),
            kind: "human".into(),
            at: (js_sys::Date::now() / 1000.) as u64,
            text,
            target,
            reply_to: None,
            channel: None,
        };
        self.pending = Some(
            message
                .sign(&self.signer)
                .ok_or("Check the recipient, line count and message length.")?,
        );
        Ok(())
    }
    /// A retry sends exactly the same signed event and cursor. Neither a
    /// timeout nor a partial read is a delivery receipt.
    pub async fn poll(&mut self) -> Result<String, JsValue> {
        let response = match timeout(Duration::from_secs(15), self.exchange()).await {
            Ok(Ok(r)) => r,
            // The host shares no room protocol with this page. Reported as
            // its own status so the page can say what to do.
            Ok(Err(Failure::Protocol)) => {
                self.open = false;
                self.conn = None;
                return Ok(r#"{"status":"protocol_mismatch"}"#.into());
            }
            _ => {
                self.conn = None;
                self.relay = (self.relay + 1) % self.relays.len();
                return Err("Unable to reach the host.".into());
            }
        };
        match &response {
            Response::Open {
                members,
                events,
                accepted,
                channels,
                ..
            } => {
                if !members.iter().any(|m| m.id == self.me && m.guest)
                    || accepted.as_ref() != self.pending.as_ref().map(|p| &p.message.id)
                {
                    return Err("Unexpected host receipt.".into());
                }
                self.open = true;
                self.pending = None;
                if let Some((last, _)) = events.last() {
                    self.after = *last;
                }
                if let Some(list) = channels {
                    self.channels = self.channels.max(list.channels.version);
                }
            }
            Response::Rejected { id } => {
                if self.pending.as_ref().is_none_or(|p| p.message.id != *id) {
                    return Err("Unexpected host receipt.".into());
                }
                self.pending = None;
            }
            Response::Declined | Response::Removed | Response::Ended => {
                self.open = false;
                self.pending = None;
                self.conn = None;
                self.ep = None;
            }
            Response::Pending => {
                self.open = false;
            }
            Response::UpdateRequired { .. } => {
                self.open = false;
                self.conn = None;
            }
        }
        serde_json::to_string(&response).map_err(|_| "Invalid response.".into())
    }
}

enum Failure {
    Protocol,
    Other,
}
impl From<()> for Failure {
    fn from(_: ()) -> Self {
        Self::Other
    }
}
/// The host closed the handshake because it doesn't speak our protocol.
fn protocol_refused(e: &ConnectError) -> bool {
    let reason = match e {
        ConnectError::Connection { source, .. } => source,
        ConnectError::Connecting {
            source: ConnectingError::ConnectionError { source, .. },
            ..
        } => source,
        _ => return false,
    };
    // TLS alert 120, no_application_protocol.
    matches!(reason, ConnectionError::ConnectionClosed(c) if c.error_code == TransportErrorCode::crypto(120))
}

impl Guest {
    async fn exchange(&mut self) -> Result<Response, Failure> {
        if self.ep.is_none() {
            // The browser has no UDP listener. Do not rely on DNS discovery
            // or direct addresses. A host's own relays come from the signed-off
            // canonical invite and pass the same checks as the daemon's; with
            // them the guest never contacts the built-in relays at all.
            let mode = match &self.invite.relays {
                Some(_) => RelayMode::custom(
                    self.relays
                        .iter()
                        .map(|u| u.parse())
                        .collect::<Result<Vec<_>, _>>()
                        .map_err(|_| ())?,
                ),
                None => RelayMode::Default,
            };
            self.ep = Some(
                Endpoint::builder(presets::Minimal)
                    .clear_address_lookup()
                    .relay_mode(mode)
                    .min_relay_protocol_version(iroh::RelayProtocolVersion::V3)
                    .secret_key(SecretKey::from_bytes(&self.signer.to_bytes()))
                    .alpns(vec![ALPN.to_vec()])
                    .bind()
                    .await
                    .map_err(|_| ())?,
            );
        }
        if self.conn.is_none() {
            let relay = self.relays[self.relay].parse().map_err(|_| ())?;
            let dest = EndpointAddr::from_parts(self.peer, [TransportAddr::Relay(relay)]);
            self.conn = Some(
                self.ep
                    .as_ref()
                    .ok_or(())?
                    .connect(dest, ALPN)
                    .await
                    .map_err(|e| {
                        if protocol_refused(&e) {
                            Failure::Protocol
                        } else {
                            Failure::Other
                        }
                    })?,
            );
        }
        let conn = self.conn.as_ref().ok_or(())?;
        if conn.remote_id() != self.peer || conn.alpn() != ALPN {
            return Err(Failure::Other);
        }
        let request = Request {
            room: self.invite.room.clone(),
            presence: None,
            name: self.name.clone(),
            guest: true,
            nonce: (!self.open).then(|| self.invite.nonce.clone()),
            after: self.after,
            post: self.pending.clone(),
            protocol: Some(PROTOCOL),
            app: Some(APP_VERSION.into()),
            relay: None,
            leave: false,
            channels: Some(self.channels),
            board: None,
            boards: None,
        };
        let packet = serde_json::to_vec(&request).map_err(|_| ())?;
        if packet.len() > MAX_REQUEST {
            return Err(Failure::Other);
        }
        let (mut tx, mut rx) = conn.open_bi().await.map_err(|_| ())?;
        tx.write_all(&packet).await.map_err(|_| ())?;
        tx.finish().map_err(|_| ())?;
        let bytes = rx.read_to_end(MAX_RESPONSE).await.map_err(|_| ())?;
        let reply: Response = serde_json::from_slice(&bytes).map_err(|_| ())?;
        if !reply.verify(&self.invite.room, &self.invite.host, &self.me, self.after) {
            return Err(Failure::Other);
        }
        Ok(reply)
    }
}
