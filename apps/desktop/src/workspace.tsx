import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import {
  Bell,
  BellOff,
  Bird,
  Check,
  ChevronRight,
  CirclePlus,
  Copy,
  Hash,
  Link,
  LockKeyhole,
  Menu,
  Search,
  Settings2,
  Users,
  X,
} from "lucide-react";
import { Carrier } from "./carrier.tsx";
import { ChatHistory, WriteMessage } from "./room-view.tsx";
import { Agents, MyPigeon, RequestReview } from "./agent-view.tsx";
import { badge, title } from "./unread.ts";
import {
  latestMention,
  mentionAlert,
  mentionRooms,
  requestAlerts,
  type Alert,
  type NotifySettings,
} from "./notify.ts";
import { SearchPanel } from "./search-panel.tsx";
import { isFindShortcut } from "./search.ts";
import {
  initials,
  type API,
  type Inbox,
  type Message,
  type Room,
} from "./view-api.ts";
import "./workspace.css";

const SILENT: NotifySettings = { enabled: false, preview: false, muted: [] };

type Panel =
  | "New room"
  | "Join a room"
  | "Your profile"
  | "Share invite"
  | "Room members"
  | "Your pigeon"
  | "Rooms"
  | "Requests"
  | "Search";
type WorkspaceState = {
  name: string;
  release?: string;
  rooms: Room[];
  rows: Message[];
  inbox: Inbox[];
  room: string;
};

function Sheet({
  title,
  close,
  children,
}: {
  title: Panel;
  close: () => void;
  children: ReactNode;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    ref.current?.showModal();
    return () => ref.current?.close();
  }, []);
  return (
    <dialog ref={ref} aria-label={title} onCancel={close}>
      <div className="row spread">
        <h2>{title}</h2>
        <button aria-label="Close" onClick={close}>
          <X />
        </button>
      </div>
      {children}
    </dialog>
  );
}

/** Only a plain release tag from the daemon is ever shown. */
function releaseTag(tag: unknown) {
  return typeof tag === "string" && /^v\d{1,9}\.\d{1,9}\.\d{1,9}$/.test(tag)
    ? tag
    : undefined;
}

function systemPermission(): NotificationPermission | "unsupported" {
  return typeof Notification === "undefined"
    ? "unsupported"
    : Notification.permission;
}

function note({ state, compat, direct }: Pick<Room, "state" | "compat" | "direct">) {
  if (compat === "host_outdated")
    return "The host’s Pigeon is out of date. Messages will sync once they update.";
  if (compat === "update_required")
    return "This room needs a newer Pigeon. Update Pigeon to keep syncing.";
  switch (state) {
    case "pending":
      return "Waiting for the host to approve you. Keep this window open.";
    case "declined":
      return "The host declined this profile’s request to join.";
    case "removed":
      return "You’re no longer a member of this room.";
    case "offline":
      return direct
        ? "Host offline. Messages go straight to teammates who are online."
        : "Host offline. Pigeon will retry when they reconnect.";
    default:
      return "";
  }
}

export function Workspace({ api }: { api: API }) {
  const [data, set] = useState<WorkspaceState>();
  const [offline, connectionLost] = useState(false);
  const [roomId, select] = useState("");
  const [panel, open] = useState<Panel>();
  const [input, type] = useState("");
  const [invite, reveal] = useState("");
  const [copied, mark] = useState(false);
  const [busy, pending] = useState(false);
  const [error, warn] = useState("");
  const [agents, solo] = useState(false);
  const [revision, tick] = useState(0);
  const refresh = () => tick((x) => x + 1);
  const [notify, setNotify] = useState<NotifySettings>();
  const [toasts, setToasts] = useState<Alert[]>([]);
  const [permission, setPermission] = useState(systemPermission);
  // What the person is looking at, read by the polling loop without restarting it.
  const view = useRef({ room: "", agents: false, requests: false });
  const before = useRef<{ rooms?: Room[]; inbox?: Inbox[] }>({});
  const shown = useRef(new Set<string>());
  useEffect(() => {
    let live = true,
      timer = 0;
    async function read() {
      try {
        const status = await api<{
          name: string;
          release?: { latest?: string };
        }>({ op: "status" });
        const current = status.name;
        if (!live) return;
        const rooms = current ? await api<Room[]>({ op: "rooms" }) : [];
        if (!rooms.some((r) => r.id === "local"))
          rooms.unshift({
            id: "local",
            name: "Local",
            owner: true,
            state: "open",
            pending: [],
            members: [{ name: current, id: "self", mine: true, online: true }],
          });
        const active = rooms.find((r) => r.id === roomId) ?? rooms[0];
        const [rows, inbox, settings] = await Promise.all([
          current && (active.state === "open" || active.state === "offline")
            ? api<Message[]>({ op: "tail", room: active.id, limit: 100 })
            : [],
          current ? api<Inbox[]>({ op: "ask_inbox" }) : [],
          // An older daemon may not know this op; stay quiet rather than offline.
          api<NotifySettings>({ op: "notify_settings" }).catch(() => SILENT),
        ]);
        if (!live) return;
        set({
          name: current,
          release: releaseTag(status.release?.latest),
          rooms,
          room: active.id,
          rows,
          inbox,
        });
        setNotify(settings);
        void announce(rooms, inbox, settings, active.id, rows);
        connectionLost(false);
      } catch {
        if (live) connectionLost(true);
      } finally {
        if (live) timer = window.setTimeout(read, document.hidden ? 4500 : 850);
      }
    }
    void read();
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [roomId, api, revision]);
  async function announce(
    rooms: Room[],
    inbox: Inbox[],
    settings: NotifySettings,
    active: string,
    rows: Message[],
  ) {
    const looking = document.visibilityState === "visible" && document.hasFocus();
    const at = {
      room: view.current.agents ? "" : active,
      visible: looking,
    };
    const prior = before.current;
    before.current = { rooms, inbox };
    const alerts = requestAlerts(prior.inbox, inbox, rooms, settings, {
      ...at,
      requests: view.current.requests,
    });
    for (const id of mentionRooms(prior.rooms, rooms, settings, at)) {
      const r = rooms.find((x) => x.id === id)!;
      try {
        const recent =
          id === active
            ? rows
            : await api<Message[]>({ op: "tail", room: id, limit: 100 });
        const m = latestMention(recent, r.mine);
        if (m) alerts.push(mentionAlert(r, m, settings));
      } catch {
        // The badge still shows the mention.
      }
    }
    for (const alert of alerts) deliver(alert);
  }
  function deliver(alert: Alert) {
    if (shown.current.has(alert.key)) return;
    shown.current.add(alert.key);
    const open = () => {
      window.focus();
      if (alert.request) show("Requests");
      else go(alert.room);
    };
    if (systemPermission() === "granted") {
      try {
        const n = new Notification(alert.title, {
          body: alert.body,
          tag: alert.key,
        });
        n.onclick = () => {
          open();
          n.close();
        };
        return;
      } catch {
        // Fall back to an in-window notice.
      }
    }
    setToasts((all) => [...all.slice(-2), alert]);
    window.setTimeout(
      () => setToasts((all) => all.filter((a) => a.key !== alert.key)),
      8000,
    );
  }
  function changeNotify(change: Record<string, string | boolean>) {
    void run(async () => {
      setNotify(
        await api<NotifySettings>({ op: "notify_settings", ...change }),
      );
    }, "Couldn’t save notification settings. Try again.");
  }
  async function allowSystem() {
    if (typeof Notification === "undefined") return;
    try {
      await Notification.requestPermission();
    } finally {
      setPermission(systemPermission());
    }
  }
  useEffect(() => {
    function find(e: KeyboardEvent) {
      if (!isFindShortcut(e)) return;
      e.preventDefault();
      show("Search");
    }
    window.addEventListener("keydown", find);
    return () => window.removeEventListener("keydown", find);
  });
  function show(next?: Panel) {
    warn("");
    type(next === "Your profile" ? (data?.name ?? "") : "");
    mark(false);
    reveal("");
    open(next);
  }
  function go(id: string) {
    select(id);
    solo(false);
    show();
  }
  const room = data?.rooms.find((r) => r.id === data.room);
  view.current = {
    room: data?.room ?? "",
    agents,
    requests: panel === "Requests",
  };
  useEffect(() => {
    document.title = title(data?.rooms ?? []);
  }, [data?.rooms]);
  const markRead = useCallback(
    (through: string) => {
      if (!room || room.id === "local") return;
      api({ op: "read", room: room.id, through })
        .then(refresh)
        .catch(() => undefined);
    },
    [api, room?.id],
  );
  async function run(action: () => Promise<void>, reason: string) {
    if (busy) return;
    pending(true);
    warn("");
    try {
      await action();
      refresh();
    } catch (e) {
      warn(
        (e instanceof Error ? e.message : e) === "invite_needs_update"
          ? "This invite needs a newer Pigeon. Update Pigeon, then join again."
          : reason,
      );
    } finally {
      pending(false);
    }
  }
  function saveName() {
    if (!input.trim()) return;
    void run(async () => {
      await api({ op: "profile", name: input.trim() });
      show();
    }, "Choose a shorter display name without line breaks.");
  }
  async function create(existing = false) {
    await run(async () => {
      const res = await api<{ id: string; link: string }>(
        existing
          ? { op: "invite", room: room!.id }
          : { op: "invite", name: input.trim() },
      );
      select(res.id);
      solo(false);
      show("Share invite");
      reveal(res.link);
    }, "Couldn’t create an invite. Check your name and connection, then try again.");
  }
  function join() {
    if (!input.trim()) return;
    void run(async () => {
      const res = await api<{ id: string }>({ op: "join", link: input.trim() });
      go(res.id);
    }, "Couldn’t join. Check the full link, ask for a fresh one and make sure the host is online.");
  }
  function decide(op: "approve" | "decline" | "remove", member: string) {
    void run(async () => {
      await api({ op, member, room: room!.id });
    }, "This request may have changed. Check the member list and try again.");
  }
  const nameForm = (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        saveName();
      }}
    >
      <label>
        Display name
        <input
          autoFocus
          required
          maxLength={32}
          autoComplete="off"
          value={input}
          onChange={(e) => type(e.target.value)}
          placeholder="Your name"
        />
      </label>
      <div className="row spread">
        <span className="badge">{initials(input) || "?"}</span>
        <button className="primary" disabled={busy || !input.trim()}>
          {data?.name ? "Save" : "Continue"}
          <ChevronRight />
        </button>
      </div>
    </form>
  );
  if (!data || !room || !data.name)
    return (
      <div className="workspace entry-screen">
        <section>
          <Carrier labelled />
          <h1>
            {offline
              ? "Pigeon is offline"
              : !data
                ? "Connecting…"
                : "What should we call you?"}
          </h1>
          {offline ? (
            <>
              <p>
                {import.meta.env.MODE === "browser"
                  ? "Open a new window with pigeon web in your terminal."
                  : "Check that Pigeon is installed with its background service."}
              </p>
              <button className="primary" onClick={refresh}>
                Retry
              </button>
            </>
          ) : (
            data && nameForm
          )}
          {error && <p role="alert">{error}</p>}
        </section>
      </div>
    );
  const local = room.id === "local";
  const asks = data.inbox.filter((q) =>
    ["checking", "running", "review", "publishing"].includes(q.status),
  );
  const here = asks.filter((q) => q.room === room.id);
  const nav = (
    <>
      <div className="brand">
        <Carrier labelled />
        pigeon
      </div>
      <button
        onClick={() => {
          show();
          solo(true);
        }}
        aria-current={agents}
      >
        <Bird />
        Your agents
      </button>
      <button onClick={() => show("Requests")}>
        <LockKeyhole />
        Requests{asks.length > 0 && <b>{asks.length}</b>}
      </button>
      <div className="row spread">
        <h3>Rooms</h3>
        <button
          aria-label="Create a room"
          title="Create a room"
          onClick={() => show("New room")}
        >
          <CirclePlus />
        </button>
      </div>
      <nav aria-label="Your rooms">
        {data.rooms.map((r) => {
          const count = badge(r);
          return (
            <button
              key={r.id}
              onClick={() => go(r.id)}
              aria-current={!agents && room.id === r.id}
              className={count ? "unread" : undefined}
            >
              <Hash />
              <span dir="auto">{r.name}</span>
              {r.pending.length > 0 && (
                <b title="Waiting to join">{r.pending.length}</b>
              )}
              {count && (
                <b
                  className={count.mention ? "count mention" : "count"}
                  aria-label={count.label}
                  title={count.label}
                >
                  {count.text}
                </b>
              )}
            </button>
          );
        })}
      </nav>
      <button onClick={() => show("Join a room")}>
        <Link />
        Join a room
      </button>
      {data.release && (
        <p className="update-hint" role="status">
          Pigeon {data.release} is available. Run <code>pigeon update</code>{" "}
          in a terminal.
        </p>
      )}
      <button className="identity" onClick={() => show("Your profile")}>
        <span className="badge">{initials(data.name)}</span>
        <strong>{data.name}</strong>
        <Settings2 />
      </button>
    </>
  );
  const people = (
    <>
      <h3>Members · {room.members.length}</h3>
      {room.members.map((m) => (
        <div className="person" key={m.id}>
          <span className="badge">{initials(m.name)}</span>
          <div>
            <strong dir="auto">{m.name}</strong>
            <small>
              {m.mine
                ? "You"
                : [
                    m.guest && "Browser guest",
                    m.online === false ? "Offline" : "Online",
                    m.outdated && "Pigeon out of date",
                  ]
                    .filter(Boolean)
                    .join(" · ")}
            </small>
          </div>
          {panel === "Room members" && room.owner && !m.mine && (
            <button
              aria-label={"Remove " + m.name}
              onClick={() => {
                if (confirm("Remove " + m.name + " from this room?"))
                  decide("remove", m.id);
              }}
            >
              <X />
            </button>
          )}
        </div>
      ))}
    </>
  );
  const controls = (
    <div className="row shortcuts">
      <button disabled={busy} onClick={() => show("New room")}>
        <CirclePlus />
        Create a room
      </button>
      <button onClick={() => show("Join a room")}>
        <Link />
        Join with a link
      </button>
    </div>
  );
  const review = (q: Inbox) => (
    <RequestReview
      key={q.request_id + q.status}
      api={api}
      room={data.rooms.find((r) => r.id === q.room) ?? room}
      row={q}
      done={refresh}
    />
  );
  return (
    <div className="workspace">
      <aside className="nav">{nav}</aside>
      <main>
        <header>
          <button
            className="mobile-toggle"
            aria-label="Show rooms"
            onClick={() => show("Rooms")}
          >
            <Menu />
          </button>
          {agents ? (
            <>
              <Bird />
              <h1>Your agents</h1>
            </>
          ) : (
            <>
              <Hash />
              <h1 dir="auto">{room.name}</h1>
              {!local && room.state === "open" && (
                <>
                  {room.owner && (
                    <button disabled={busy} onClick={() => create(true)}>
                      <Link />
                      Invite
                    </button>
                  )}
                  {notify && (
                    <button
                      title={
                        notify.muted.includes(room.id)
                          ? "Unmute this room"
                          : "Mute this room’s notifications"
                      }
                      aria-label={
                        notify.muted.includes(room.id)
                          ? "Unmute this room"
                          : "Mute this room’s notifications"
                      }
                      aria-pressed={notify.muted.includes(room.id)}
                      disabled={busy}
                      onClick={() =>
                        changeNotify({
                          room: room.id,
                          muted: !notify.muted.includes(room.id),
                        })
                      }
                    >
                      {notify.muted.includes(room.id) ? <BellOff /> : <Bell />}
                    </button>
                  )}
                  <button
                    title="Your pigeon"
                    aria-label="Your pigeon"
                    onClick={() => show("Your pigeon")}
                  >
                    <Bird />
                  </button>
                  <button
                    aria-label="Room members"
                    onClick={() => show("Room members")}
                  >
                    <Users />
                    {room.members.length}
                  </button>
                </>
              )}
            </>
          )}
          <button
            className="search-open"
            title="Search messages (Ctrl+F or ⌘F)"
            aria-label="Search messages"
            onClick={() => show("Search")}
          >
            <Search />
          </button>
        </header>
        {offline && (
          <div role="alert">
            Connection lost. Reconnecting…
            <button onClick={refresh}>Retry now</button>
          </div>
        )}
        {error && !panel && <p role="alert">{error}</p>}
        {agents ? (
          <Agents api={api} />
        ) : (
          <>
            {local && controls}
            {note(room) && (
              <p className="state" role="status">
                {note(room)}
              </p>
            )}
            {room.owner && room.pending.length > 0 && (
              <div className="queue">
                {room.pending.map((p) => (
                  <section key={p.id} className="row admission">
                    <span className="badge">{initials(p.name)}</span>
                    <div>
                      <strong>{p.name}</strong> wants to join
                      {p.guest && " from a browser"}
                      <small>{p.id.slice(0, 10)}</small>
                    </div>
                    <button
                      disabled={busy}
                      onClick={() => decide("decline", p.id)}
                    >
                      Decline
                    </button>
                    <button
                      disabled={busy}
                      className="primary"
                      onClick={() => decide("approve", p.id)}
                    >
                      Approve
                    </button>
                  </section>
                ))}
              </div>
            )}
            {here.length > 0 && <div className="queue">{here.map(review)}</div>}
            {(room.state === "open" || room.state === "offline") && (
              <ChatHistory
                key={"messages" + room.id}
                rows={data.rows}
                firstUnread={room.first_unread}
                unread={room.unread}
                read={markRead}
              />
            )}
            {(room.state === "open" || room.state === "offline") &&
              !offline && (
                <WriteMessage
                  key={"composer" + room.id}
                  api={api}
                  room={room.id}
                  members={room.members}
                  sent={refresh}
                />
              )}
          </>
        )}
      </main>
      {!agents && !local && room.state === "open" && (
        <aside className="members">{people}</aside>
      )}
      <div className="toasts" role="status" aria-live="polite">
        {toasts.map((t) => (
          <section key={t.key} className="toast">
            <button
              className="toast-open"
              onClick={() => {
                setToasts((all) => all.filter((a) => a.key !== t.key));
                if (t.request) show("Requests");
                else go(t.room);
              }}
            >
              <strong dir="auto">{t.title}</strong>
              <span dir="auto">{t.body}</span>
            </button>
            <button
              aria-label="Dismiss"
              onClick={() =>
                setToasts((all) => all.filter((a) => a.key !== t.key))
              }
            >
              <X />
            </button>
          </section>
        ))}
      </div>
      {panel && (
        <Sheet title={panel} close={() => show()}>
          {panel === "Rooms" && <div className="nav">{nav}</div>}
          {panel === "Room members" && people}
          {panel === "Search" && (
            <SearchPanel
              api={api}
              room={agents ? undefined : room.id}
              roomName={room.name}
              open={go}
            />
          )}
          {panel === "Your profile" && nameForm}
          {panel === "Your profile" && notify && (
            <fieldset className="notify-settings">
              <legend>Notifications</legend>
              <label className="tick">
                <input
                  type="checkbox"
                  checked={notify.enabled}
                  disabled={busy}
                  onChange={(e) => {
                    changeNotify({ enabled: e.target.checked });
                    if (e.target.checked && permission === "default")
                      void allowSystem();
                  }}
                />
                Notify me about mentions and requests for my pigeon
              </label>
              <label className="tick">
                <input
                  type="checkbox"
                  checked={notify.preview}
                  disabled={busy || !notify.enabled}
                  onChange={(e) => changeNotify({ preview: e.target.checked })}
                />
                Show message text in notifications
              </label>
              <small>
                {permission === "granted"
                  ? "Shown as system notifications."
                  : permission === "unsupported"
                    ? "This window can’t show system notifications, so Pigeon shows them here instead."
                    : permission === "denied"
                      ? "System notifications are blocked for Pigeon, so they appear in this window instead."
                      : "Pigeon shows them in this window until you allow system notifications."}
              </small>
              {permission === "default" && notify.enabled && (
                <button onClick={() => void allowSystem()}>
                  <Bell />
                  Allow system notifications
                </button>
              )}
            </fieldset>
          )}
          {panel === "Your pigeon" && (
            <MyPigeon key={room.id} api={api} room={room} />
          )}
          {panel === "Requests" &&
            (asks.length ? asks.map(review) : <p>No pending requests.</p>)}
          {(panel === "Join a room" || panel === "New room") && (
            <form
              onSubmit={(e) => {
                e.preventDefault();
                if (panel === "Join a room") join();
                else void create();
              }}
            >
              <label>
                {panel === "Join a room" ? "Invite link" : "Room name"}
                <input
                  required
                  autoFocus
                  autoComplete="off"
                  value={input}
                  onChange={(e) => type(e.target.value)}
                  maxLength={panel === "Join a room" ? 4096 : 64}
                />
              </label>
              <button className="primary" disabled={busy || !input.trim()}>
                {panel === "Join a room"
                  ? "Request to join"
                  : "Create and invite"}
              </button>
            </form>
          )}
          {panel === "Share invite" && (
            <>
              <label>
                Invite link
                <input
                  readOnly
                  value={invite}
                  onFocus={(e) => e.currentTarget.select()}
                />
              </label>
              <p>
                Send this privately. You’ll approve the person who opens it.
              </p>
              <button
                className="primary"
                onClick={async () => {
                  try {
                    await navigator.clipboard.writeText(invite);
                    mark(true);
                  } catch {
                    warn("Select the invite above and copy it manually.");
                  }
                }}
              >
                {copied ? <Check /> : <Copy />}
                {copied ? "Copied" : "Copy link"}
              </button>
            </>
          )}
          {error && <p role="alert">{error}</p>}
        </Sheet>
      )}
    </div>
  );
}
