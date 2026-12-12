//! A single ephemeral room. Only this task owns Iroh, identities, temporary
//! storage and admission. The renderer cannot choose an address or file path.
use pigeon_iroh_proof::{
    Chat, Delivery, Error, Guest, MAX_MESSAGE_BYTES, RelayRoute, Session, valid_message,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::{sync::mpsc, task::JoinHandle, time::timeout};
use zeroize::Zeroizing;

const REFUSED: &str = "Pair action unavailable";
const MAX_ROWS: usize = 40;
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase", deny_unknown_fields)]
pub enum Action {
    Status {},
    Host {},
    Reveal {},
    Join {
        code: Zeroizing<String>,
        pin: String,
    },
    Approve {
        pin: String,
    },
    Deny {},
    Send {
        body: String,
    },
    Retry {},
    Revoke {},
    Leave {},
}

#[derive(Clone, Copy, Default, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Phase {
    #[default]
    Idle,
    Starting,
    Hosting,
    Joining,
    Review,
    Open,
    Blocked,
}

#[derive(Clone, Serialize)]
struct Message {
    body: String,
    mine: bool,
    delivered: bool,
}

#[derive(Clone, Default, Serialize)]
pub struct View {
    phase: Phase,
    owner: bool,
    pin: Option<String>,
    code: Option<Zeroizing<String>>,
    messages: VecDeque<Message>,
    sending: bool,
    pending: usize,
    expires: Option<u64>,
}

impl View {
    fn push(&mut self, body: String, mine: bool, delivered: bool) {
        if self.messages.len() == MAX_ROWS {
            self.messages.pop_front();
        }
        self.messages.push_back(Message {
            body,
            mine,
            delivered,
        });
    }
}

#[derive(Default)]
struct Shared {
    view: View,
    // Never included in poll responses, history or logs.
    invitation: Option<Zeroizing<String>>,
}

struct Active {
    state: Arc<Mutex<Shared>>,
    control: mpsc::Sender<Action>,
    task: JoinHandle<()>,
}

impl Drop for Active {
    fn drop(&mut self) {
        // Cancels admission, review and in-flight sends too. The next session
        // has its own state, so stale work cannot overwrite its status.
        self.task.abort();
    }
}

#[derive(Default)]
struct Slot {
    active: Option<Active>,
    last_start: Option<Instant>,
}

#[derive(Default)]
pub struct Bridge {
    slot: Mutex<Slot>,
    route: Option<RelayRoute>,
}

// Parse before building the webview. There is no default relay and no
// fallback to a local session when relay configuration is invalid.
pub fn launch(args: &[std::ffi::OsString]) -> Result<Option<Bridge>> {
    match args {
        [mode] if mode == "--paired" => Ok(Some(Bridge::default())),
        [mode, flag, value] if mode == "--paired" && flag == "--relay" => {
            let route = RelayRoute::parse(value.to_str().ok_or(REFUSED)?).map_err(|_| REFUSED)?;
            Ok(Some(Bridge {
                route: Some(route),
                ..Bridge::default()
            }))
        }
        [mode, ..] if mode == "--paired" => Err(REFUSED),
        _ => Ok(None),
    }
}

fn hex(s: &str) -> bool {
    s.bytes()
        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn valid_pin(value: &str) -> bool {
    value.len() == 64 && hex(value)
}

impl Bridge {
    pub fn relayed(&self) -> bool {
        self.route.is_some()
    }

    fn apply(&self, action: Action) -> Result<View> {
        use Action::*;
        let mut slot = self.slot.lock().map_err(|_| REFUSED)?;
        if matches!(action, Leave {}) {
            slot.active = None;
            return Ok(View::default());
        }
        let Some(active) = slot.active.as_ref() else {
            let owner = match &action {
                Status {} => return Ok(View::default()),
                Host {} => true,
                Join { code, pin }
                    if valid_pin(pin)
                        && (2..=1024).contains(&code.len())
                        && code.len().is_multiple_of(2)
                        && hex(code) =>
                {
                    false
                }
                _ => return Err(REFUSED),
            };
            // Do not spawn a new network worker on every double-click or reset.
            if slot
                .last_start
                .is_some_and(|t| t.elapsed() < Duration::from_secs(1))
            {
                return Err(REFUSED);
            }
            slot.last_start = Some(Instant::now());
            let view = View {
                owner,
                phase: Phase::Starting,
                ..View::default()
            };
            let state = Arc::new(Mutex::new(Shared {
                view: view.clone(),
                invitation: None,
            }));
            let (control, inbox) = mpsc::channel(1);
            let actor = state.clone();
            let route = self.route.clone();
            let task = tokio::spawn(async move {
                let _ = run(action, inbox, &actor, route).await;
                if let Ok(mut current) = actor.lock() {
                    *current = blocked();
                }
            });
            slot.active = Some(Active {
                state,
                control,
                task,
            });
            return Ok(view);
        };
        let mut current = active.state.lock().map_err(|_| REFUSED)?;
        // A slow send must not keep expired content visible to pollers.
        let expired = current.view.expires.is_some_and(|end| {
            !SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .is_ok_and(|now| now.as_secs() < end)
        });
        if expired || active.task.is_finished() {
            active.task.abort();
            *current = blocked();
        }
        let v = &current.view;
        match &action {
            Status {} => return Ok(v.clone()),
            Reveal {} if v.phase == Phase::Hosting => {
                let mut output = v.clone();
                output.code = Some(current.invitation.take().ok_or(REFUSED)?);
                return Ok(output);
            }
            Approve { pin } if v.phase == Phase::Review && valid_pin(pin) => (),
            Deny {} if v.phase == Phase::Review => (),
            Send { body }
                if v.phase == Phase::Open
                    && !v.sending
                    && v.pending == 0
                    && valid_message(body) => {}
            Retry {} if v.phase == Phase::Open && !v.sending && v.pending != 0 => (),
            Revoke {} if v.phase == Phase::Open && !v.sending && v.owner => (),
            _ => return Err(REFUSED),
        }
        let sending = matches!(action, Send { .. } | Retry {});
        active.control.try_send(action).map_err(|_| REFUSED)?;
        if sending {
            current.view.sending = true;
        } else {
            current.view.phase = Phase::Starting;
        }
        Ok(current.view.clone())
    }
}

fn blocked() -> Shared {
    Shared {
        view: View {
            phase: Phase::Blocked,
            ..View::default()
        },
        invitation: None,
    }
}

type State = Arc<Mutex<Shared>>;
fn update(state: &State, change: impl FnOnce(&mut Shared)) -> std::result::Result<(), Error> {
    let mut current = state.lock().map_err(|_| Error::Closed)?;
    change(&mut current);
    Ok(())
}

async fn run(
    start: Action,
    mut input: mpsc::Receiver<Action>,
    state: &State,
    route: Option<RelayRoute>,
) -> std::result::Result<(), Error> {
    let mut room = match start {
        Action::Host {} => {
            let mut session = match route {
                Some(route) => Session::host_relay(route).await?,
                None => Session::host_code().await?,
            };
            let code = session.invite_code()?;
            update(state, |s| {
                s.invitation = Some(code);
                s.view.pin = Some(session.pin());
                s.view.phase = Phase::Hosting;
            })?;
            let request = session.review().await?;
            update(state, |s| {
                s.invitation = None;
                s.view.pin = None;
                s.view.phase = Phase::Review;
            })?;
            match timeout(Duration::from_secs(20), input.recv()).await {
                Ok(Some(Action::Approve { pin })) => request.approve(&pin).await?,
                _ => return request.decline().await,
            }
        }
        Action::Join { code, pin } => {
            let guest = match route {
                Some(route) => Guest::new_relay(route).await?,
                None => Guest::new().await?,
            };
            update(state, |s| {
                s.view.phase = Phase::Joining;
                s.view.pin = Some(guest.pin());
            })?;
            guest.join_code(&code, &pin).await?
        }
        _ => return Err(Error::Invalid),
    };
    update(state, |s| {
        s.view.phase = Phase::Open;
        s.view.pin = None;
        s.view.expires = Some(room.expires_at());
    })?;
    exchange(&mut room, &mut input, state).await
}

async fn exchange(
    room: &mut Chat,
    input: &mut mpsc::Receiver<Action>,
    state: &State,
) -> std::result::Result<(), Error> {
    loop {
        update(state, |s| s.view.expires = Some(room.expires_at()))?;
        tokio::select! {
            biased;
            action = input.recv() => match action {
                Some(Action::Send { body }) => {
                    let delivered = room.send(&body).await? == Delivery::Delivered;
                    update(state, |s| {
                        s.view.push(body, true, delivered);
                        s.view.pending = usize::from(!delivered);
                        s.view.sending = false;
                    })?;
                }
                Some(Action::Retry {}) => {
                    room.retry().await?;
                    let pending = room.pending()?;
                    update(state, |s| {
                        s.view.pending = pending;
                        s.view.sending = false;
                        if pending == 0 {
                            for m in &mut s.view.messages {
                                if m.mine { m.delivered = true; }
                            }
                        }
                    })?;
                }
                Some(Action::Revoke {}) => return room.revoke(),
                _ => return Err(Error::Closed),
            },
            text = tokio::time::timeout(std::time::Duration::from_secs(20), room.receive()) => {
                let Ok(text) = text else {continue;};
                let body = text?;
                update(state, |s| s.view.push(body, false, true))?;
            }
        }
    }
}

// Never echo raw serde diagnostics, private codes, or peer text. Permit
// exactly one flat action with bounded strings, before cloning any fields.
fn parse(value: &serde_json::Value) -> Result<Action> {
    let root = value.as_object().filter(|o| o.len() == 1).ok_or(REFUSED)?;
    let action = root.get("action").ok_or(REFUSED)?;
    let fields = action.as_object().filter(|o| o.len() <= 3).ok_or(REFUSED)?;
    for (key, value) in fields {
        let limit = match key.as_str() {
            "type" => 8,
            "body" => MAX_MESSAGE_BYTES,
            "pin" => 64,
            "code" => 1024,
            _ => return Err(REFUSED),
        };
        if !value.as_str().is_some_and(|s| s.len() <= limit) {
            return Err(REFUSED);
        }
    }
    Action::deserialize(action).map_err(|_| REFUSED)
}

#[tauri::command]
pub async fn paired(
    webview: tauri::WebviewWindow,
    state: tauri::State<'_, Bridge>,
    request: tauri::ipc::Request<'_>,
) -> Result<View> {
    if webview.label() != "paired" || !webview.url().is_ok_and(|url| super::preview_document(&url))
    {
        return Err(REFUSED);
    }
    let tauri::ipc::InvokeBody::Json(payload) = request.body() else {
        return Err(REFUSED);
    };
    state.apply(parse(payload)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn relay_requires_explicit_native_configuration_and_starts_idle() {
        let mode = |args: &[&str]| {
            let args = args
                .iter()
                .copied()
                .map(std::ffi::OsString::from)
                .collect::<Vec<_>>();
            launch(&args)
        };
        assert!(mode(&[]).unwrap().is_none());
        assert!(!mode(&["--paired"]).unwrap().unwrap().relayed());
        let relay = mode(&["--paired", "--relay", "https://relay.example"])
            .unwrap()
            .unwrap();
        assert!(relay.relayed());
        let view = relay.apply(Action::Status {}).unwrap();
        assert!(view.phase == Phase::Idle && view.pin.is_none() && view.messages.is_empty());
        assert!(!json!(view).to_string().contains("relay.example"));
        for args in [
            &["--paired", "--relay"][..],
            &["--paired", "--relay", "http://relay.example"],
            &["--paired", "--relay", "https://relay.example/path"],
            &["--paired", "--relay", "https://relay.example", "--paired"],
        ] {
            assert!(mode(args).is_err());
        }
        for action in ["host", "join", "status", "send"] {
            assert!(
                parse(&json!({"action":{"type":action, "relay":"https://relay.example"}})).is_err()
            );
        }
    }

    #[test]
    fn fixed_actions_and_bounded_data_only() {
        for payload in [
            json!({"action":{"type":"status", "path":"/tmp"}}),
            json!({"action":{"type":"join","path":"secret","pin":"bad"}}),
            json!({"action":{"type":"approve","pin":false}}),
            json!({"action":{"type":"host"},"args":"shell"}),
            json!({"action":{"type":"shell"}}),
            json!({"action":{"type":"send","body":"é".repeat(2049)}}),
            json!({"action":{"type":"reveal","body":"secret"}}),
        ] {
            assert!(matches!(parse(&payload), Err(REFUSED)));
        }
        assert!(parse(&json!({"action":{"type":"send","body":"é".repeat(2048)}})).is_ok());
        assert!(!valid_message("\u{202e}spoof"));
        assert!(valid_message("a\nb"));
        assert!(!valid_message("   "));
        assert!(valid_message("/not-a-command"));
        let bridge = Bridge::default();
        for action in [
            Action::Join {
                pin: "d".repeat(64),
                code: Zeroizing::new("../private".into()),
            },
            Action::Join {
                pin: "A".repeat(64),
                code: Zeroizing::new("00".into()),
            },
            Action::Join {
                pin: "a".repeat(64),
                code: Zeroizing::new("abc".into()),
            },
            Action::Reveal {},
            Action::Revoke {},
            Action::Deny {},
            Action::Approve {
                pin: "e".repeat(64),
            },
            Action::Retry {},
            Action::Send { body: "x".into() },
        ] {
            assert!(bridge.apply(action).is_err());
        }
        let mut view = View::default();
        for i in 0..100 {
            view.push(i.to_string(), true, true);
        }
        assert_eq!(view.messages.len(), 40);
        assert_eq!(view.messages[0].body, "60");
    }

    async fn wait(b: &Bridge, condition: impl Fn(&View) -> bool) -> View {
        timeout(Duration::from_secs(15), async {
            loop {
                let s = b.apply(Action::Status {}).unwrap();
                assert!(s.code.is_none());
                if condition(&s) {
                    return s;
                }
                assert!(s.phase != Phase::Blocked, "unexpected room closure");
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("room transition timed out")
    }

    async fn request(host: &Bridge, guest: &Bridge) -> String {
        host.apply(Action::Host {}).unwrap();
        assert!(host.apply(Action::Host {}).is_err());
        let pin = wait(host, |s| s.phase == Phase::Hosting).await.pin.unwrap();
        let code = host.apply(Action::Reveal {}).unwrap().code.unwrap();
        assert!(host.apply(Action::Reveal {}).is_err());
        guest.apply(Action::Join { code, pin }).unwrap();
        let guest_pin = wait(guest, |s| s.phase == Phase::Joining)
            .await
            .pin
            .unwrap();
        let review = wait(host, |s| s.phase == Phase::Review).await;
        assert!(review.pin.is_none());
        assert!(host.apply(Action::Reveal {}).is_err());
        guest_pin
    }

    #[tokio::test]
    async fn two_native_actors_verify_deliver_and_discard() {
        let host = Bridge::default();
        let guest = Bridge::default();
        let pin = request(&host, &guest).await;
        host.apply(Action::Approve { pin }).unwrap();
        wait(&guest, |s| s.phase == Phase::Open).await;
        wait(&host, |s| s.phase == Phase::Open).await;
        assert!(guest.apply(Action::Revoke {}).is_err());
        assert!(guest.apply(Action::Retry {}).is_err());
        for body in [
            "\n",
            "line\r\nnext",
            "a\0b",
            "a\tb",
            "a\u{0085}b",
            "a\u{2028}b",
            "a\u{202e}b",
            "a\u{2066}b",
            "\u{1b}[31mtext",
        ] {
            assert!(guest.apply(Action::Send { body: body.into() }).is_err());
        }
        for body in ["x\n".repeat(16), "é".repeat(2049)] {
            assert!(guest.apply(Action::Send { body }).is_err());
        }
        for (i, (a, b)) in [(&guest, &host), (&host, &guest)].into_iter().enumerate() {
            // Exercise the renderer's JSON boundary, the encrypted wire and
            // both views. Slash-prefixed lines remain text, not commands.
            let text = if i == 0 {
                "  Build ready 👩🏽‍💻\n\n/leave <test> 🕊️\nCafe\u{301}  ".to_owned()
            } else {
                let mut full = "✅\n".repeat(15);
                full.push_str(&"x".repeat(4096 - full.len()));
                full
            };
            let action = parse(&json!({"action":{"type":"send","body":text}})).unwrap();
            assert!(a.apply(action).unwrap().sending);
            assert!(
                a.apply(Action::Send {
                    body: "duplicate".into()
                })
                .is_err()
            );
            let received = wait(b, |s| s.messages.len() == i + 1).await;
            let sent = wait(a, |s| !s.sending).await;
            assert_eq!(received.messages[i].body, text);
            assert_eq!(sent.messages[i].body, text);
            assert_eq!(json!(received)["messages"][i]["body"], text);
            assert!(!received.messages[i].mine);
            assert!(sent.messages[i].mine && sent.messages[i].delivered);
            assert_eq!(sent.pending, 0);
        }
        host.apply(Action::Revoke {}).unwrap();
        let closed = wait(&host, |s| s.phase == Phase::Blocked).await;
        assert!(closed.messages.is_empty());
        for side in [host, guest] {
            let cleared = side.apply(Action::Leave {}).unwrap();
            assert!(cleared.phase == Phase::Idle && cleared.messages.is_empty());
        }
    }

    #[tokio::test]
    async fn declining_or_approving_a_different_pin_never_opens_chat() {
        for choice in [
            Action::Deny {},
            Action::Approve {
                pin: "0".repeat(64),
            },
        ] {
            let host = Bridge::default();
            let guest = Bridge::default();
            request(&host, &guest).await;
            host.apply(choice).unwrap();
            for side in [host, guest] {
                wait(&side, |s| s.phase == Phase::Blocked).await;
                assert!(
                    side.apply(Action::Send {
                        body: "blocked".into()
                    })
                    .is_err()
                );
            }
        }
    }
}
