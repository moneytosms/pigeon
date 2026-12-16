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
  CircleHelp,
  CirclePlus,
  Copy,
  EllipsisVertical,
  Hash,
  Gauge,
  LayoutDashboard,
  Link,
  LockKeyhole,
  Menu,
  Search,
  Settings2,
  Share2,
  Users,
  X,
} from "lucide-react";
import { defaultRoomName, inviteIn, looksLikeInvite } from "./invite-text.ts";
import { Carrier } from "./carrier.tsx";
import { ChatHistory, WriteMessage } from "./room-view.tsx";
import { Agents } from "./agent-view.tsx";
import { MyPigeon, RequestReview } from "./request-view.tsx";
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
import { errorCode } from "./capabilities.ts";
import { useCapabilities } from "./use-capabilities.ts";
import { currentChannel, type ChannelList as Channels } from "./channels.ts";
import { ChannelHeader, ChannelList } from "./channel-list.tsx";
import { ChannelManager, PinList, TopicForm } from "./channel-sheets.tsx";
import { messageExtras } from "./message-extras.tsx";
import { RoomSettings } from "./room-settings.tsx";
import { JoinWaiting } from "./join-wait.tsx";
import { InviteDetails, inviteFrom, type Invite } from "./invite-details.tsx";
import { inviteFacts } from "./fingerprint.ts";
import { END_PRESETS, endLine, endPreset, type EndPreset } from "./lifetime.ts";
import type { ReplyChip } from "./reply.ts";
import { Help } from "./help.tsx";
import { focusComposer, stepRoom, useShortcuts } from "./shortcuts.ts";
import { Board } from "./board-view.tsx";
import { Usage } from "./usage-view.tsx";
import { AgentWatch, useWatchCount } from "./watch-view.tsx";
import {
  initials,
  type API,
  type Inbox,
  type Message,
  type Room,
} from "./view-api.ts";
import "./workspace.css";
import "./rooms.css";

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
  | "Search"
  | "Room settings"
  | "Channels"
  | "Pinned messages"
  | "Channel topic"
  | "Help"
  | "Roadmap board"
  | "Usage";
type WorkspaceState = {
  name: string;
  release?: string;
  rooms: Room[];
  rows: Message[];
  inbox: Inbox[];
  room: string;
  // The room's channel list, on daemons with channels.
  channels?: Channels;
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

const sheets = {
  requests: "Requests",
  "new-room": "New room",
  "join-room": "Join a room",
  help: "Help",
} as const satisfies Record<string, Panel>;

function note({ state, compat, direct }: Pick<Room, "state" | "compat" | "direct">) {
  if (compat === "host_outdated")
    return "The host’s Pigeon is out of date. Messages will sync once they update.";
  if (compat === "update_required")
    return "This room needs a newer Pigeon. Update Pigeon to keep syncing.";
  switch (state) {
    case "declined":
      return "This link was declined or already used. Ask the host for a new link to try again.";
    case "removed":
      return "You’re no longer a member of this room. A new link from the host lets you ask to rejoin.";
    case "offline":
      return direct
        ? "Host offline. Messages go straight to teammates who are online."
        : "Host offline. Pigeon will retry when they reconnect.";
    case "leaving":
      return "Leaving. Telling the host, then this room is removed from this device.";
    case "left":
      return "You left this room. Its messages were deleted from this device.";
    case "ended":
      return "This room has ended. Its messages were deleted from this device.";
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
  const [invite, reveal] = useState<Invite>();
  const [copied, mark] = useState(false);
  const [busy, pending] = useState(false);
  const [error, warn] = useState("");
  const [agents, solo] = useState(false);
  const watching = useWatchCount(api);
  const [revision, tick] = useState(0);
  const refresh = () => tick((x) => x + 1);
  const [notify, setNotify] = useState<NotifySettings>();
  const [toasts, setToasts] = useState<Alert[]>([]);
  const [permission, setPermission] = useState(systemPermission);
  // What the person is looking at, read by the polling loop without restarting it.
  const view = useRef({ room: "", agents: false, requests: false });
  const before = useRef<{ rooms?: Room[]; inbox?: Inbox[] }>({});
  const shown = useRef(new Set<string>());
  const [channelId, pickChannel] = useState("");
  const [reply, setReply] = useState<ReplyChip>();
  const [ends, setEnds] = useState<EndPreset>("none");
  const [manageAdd, setManageAdd] = useState(false);
  // Host keys from invite links pasted here, to show while waiting.
  const [hosts, setHosts] = useState<Record<string, string>>({});
  const caps = useCapabilities(api, !offline && !!data?.name);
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
        const readable = active.state === "open" || active.state === "offline";
        const filtered = caps.channels && active.id !== "local" && readable;
        const tail = { op: "tail", room: active.id, limit: 100 };
        const [rows, inbox, settings, list] = await Promise.all([
          current && readable
            ? filtered
              ? api<Message[]>({ ...tail, channel: channelId || active.id }).catch(() => {
                  // A channel this daemon no longer knows: show #general next time.
                  pickChannel("");
                  return api<Message[]>(tail);
                })
              : api<Message[]>(tail)
            : [],
          current ? api<Inbox[]>({ op: "ask_inbox" }) : [],
          // An older daemon may not know this op; stay quiet rather than offline.
          api<NotifySettings>({ op: "notify_settings" }).catch(() => SILENT),
          filtered
            ? api<Channels>({ op: "channels", room: active.id }).catch(() => undefined)
            : undefined,
        ]);
        if (!live) return;
        set({
          name: current,
          release: releaseTag(status.release?.latest),
          rooms,
          room: active.id,
          rows,
          inbox,
          channels: list,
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
  }, [roomId, api, revision, channelId, caps.channels]);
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
    type(
      next === "Your profile"
        ? (data?.name ?? "")
        : next === "New room"
          ? defaultRoomName(data?.name ?? "")
          : "",
    );
    mark(false);
    reveal(undefined);
    setEnds("none");
    open(next);
  }
  function go(id: string) {
    select(id);
    pickChannel("");
    setReply(undefined);
    solo(false);
    show();
  }
  function goChannel(id: string) {
    pickChannel(id);
    setReply(undefined);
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
  const channel = room && currentChannel(data?.channels, channelId, room.id);
  useShortcuts((action) => {
    if (!data?.name || !room) return;
    if (action === "previous-room" || action === "next-room") {
      const ids = data.rooms.map((r) => r.id);
      go(stepRoom(ids, room.id, action === "next-room" ? 1 : -1));
    } else if (action === "focus-composer") focusComposer();
    else show(sheets[action]);
  });
  async function run(
    action: () => Promise<void>,
    reason: string | ((code: string) => string),
  ) {
    if (busy) return;
    pending(true);
    warn("");
    try {
      await action();
      refresh();
    } catch (e) {
      const code = errorCode(e);
      warn(
        code === "invite_needs_update"
          ? "This invite needs a newer Pigeon. Update Pigeon, then join again."
          : typeof reason === "string"
            ? reason
            : reason(code),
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
      const res = await api<{ id: string; link: string; expires_at?: number }>(
        existing
          ? { op: "invite", room: room!.id }
          : {
              op: "invite",
              name: input.trim(),
              ...(caps.lifetime && ends !== "none" ? { ends } : {}),
            },
      );
      select(res.id);
      pickChannel("");
      setReply(undefined);
      solo(false);
      show("Share invite");
      reveal(inviteFrom(res.id, res));
      // Copy straight away so sharing is one paste; the sheet says if it failed.
      try {
        await navigator.clipboard.writeText(res.link);
        mark(true);
      } catch {
        mark(false);
      }
    }, "Couldn’t create an invite. Check your name and connection, then try again.");
  }
  function join(text = input) {
    const link = inviteIn(text);
    if (!link) return;
    const facts = inviteFacts(link);
    // Same five minutes of grace the daemon allows for clock drift.
    if (facts?.expires && facts.expires + 300 < Date.now() / 1000) {
      warn("This invite has expired. Ask the host for a new link.");
      return;
    }
    void run(
      async () => {
        const res = await api<{ id: string }>({ op: "join", link });
        if (facts && facts.room === res.id)
          setHosts((h) => ({ ...h, [res.id]: facts.host }));
        go(res.id);
      },
      (code) =>
        code === "invite_expired"
          ? "This invite has expired. Ask the host for a new link."
          : "Couldn’t join. Check the full link, ask for a fresh one and make sure the host is online.",
    );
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
  const waitingElsewhere = data.rooms.filter(
    (r) => r.owner && r.id !== room.id && r.pending.length > 0,
  );
  const asks = data.inbox.filter((q) =>
    ["checking", "running", "review", "publishing"].includes(q.status),
  );
  const here = asks.filter((q) => q.room === room.id);
  const readable = room.state === "open" || room.state === "offline";
  const channels = !agents && !local && readable ? data.channels : undefined;
  const ending = endLine(room.ends, Date.now() / 1000);
  const extras = messageExtras({
    rows: data.rows,
    room: room.id,
    channel: channels && channel,
    replies: caps.replies,
    owner: room.owner,
    topics: caps.topics && !!channels,
    onReply: setReply,
    onPin: (message, pin) =>
      void run(async () => {
        await api({
          op: pin ? "pin" : "unpin",
          room: room.id,
          channel: channel?.id ?? room.id,
          message,
        });
      }, "Couldn’t change the pin. Only messages the host accepted can be pinned."),
  });
  function leavePending() {
    if (!room || !confirm("Cancel your request to join this room?")) return;
    const id = room.id;
    void run(async () => {
      await api({ op: "room_leave", room: id });
    }, "Couldn’t cancel the request. Try again.");
  }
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
        {watching > 0 && <b title="Agents that need you">{watching}</b>}
      </button>
      <button onClick={() => show("Requests")}>
        <LockKeyhole />
        Requests{asks.length > 0 && <b>{asks.length}</b>}
      </button>
      <button onClick={() => show("Roadmap board")}>
        <LayoutDashboard />
        Roadmap board
      </button>
      <button onClick={() => show("Usage")}>
        <Gauge />
        Usage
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
      {channels && (
        <ChannelList
          list={channels}
          current={channel}
          owner={room.owner}
          pick={goChannel}
          manage={(add) => {
            show("Channels");
            setManageAdd(add);
          }}
        />
      )}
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
      <button className="help-link" onClick={() => show("Help")}>
        <CircleHelp />
        Help
      </button>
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
              {ending && <small className="ends">{ending}</small>}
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
              {!local && readable && (caps.lifetime || caps.roomPause) && (
                <button
                  aria-label="Room settings"
                  title="Room settings"
                  onClick={() => show("Room settings")}
                >
                  <EllipsisVertical />
                </button>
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
          <div className="agents-home">
            <AgentWatch api={api} />
            <Agents api={api} />
          </div>
        ) : (
          <>
            {local && controls}
            {room.state === "pending" && (
              <JoinWaiting
                room={room}
                host={hosts[room.id]}
                cancel={caps.lifetime ? leavePending : undefined}
              />
            )}
            {note(room) && (
              <p className="state" role="status">
                {note(room)}
              </p>
            )}
            {waitingElsewhere.map((r) => (
              <div key={r.id} className="row admission elsewhere" role="status">
                <span>
                  <strong>{r.pending.map((p) => p.name).join(", ")}</strong>{" "}
                  {r.pending.length === 1 ? "wants" : "want"} to join{" "}
                  <strong>{r.name}</strong>
                </span>
                <button onClick={() => go(r.id)}>Review</button>
              </div>
            ))}
            {channels && channel && (
              <ChannelHeader
                channel={channel}
                owner={room.owner}
                topics={caps.topics}
                showPins={() => show("Pinned messages")}
                editTopic={() => show("Channel topic")}
              />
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
                key={"messages" + room.id + channelId}
                rows={data.rows}
                firstUnread={room.first_unread}
                unread={room.unread}
                read={markRead}
                above={extras.above}
                tools={extras.tools}
                emptyHint={
                  !local &&
                  room.owner &&
                  room.state === "open" &&
                  room.members.length <= 1
                    ? "Invite someone with the Invite button above."
                    : undefined
                }
              />
            )}
            {readable && !offline && channels && channel?.archived && (
              <p className="state" role="status">
                #{channel.name} is archived. You can read it, but no one can post.
              </p>
            )}
            {readable && !offline && !(channels && channel?.archived) && (
              <WriteMessage
                key={"composer" + room.id + channelId}
                api={api}
                room={room.id}
                members={room.members}
                sent={refresh}
                channel={channels && channel ? channel.id : undefined}
                reply={reply}
                clearReply={() => setReply(undefined)}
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
          {panel === "Roadmap board" && <Board api={api} />}
          {panel === "Usage" && <Usage api={api} />}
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
          {panel === "Room settings" && (
            <RoomSettings
              key={room.id}
              api={api}
              room={room}
              caps={caps}
              done={refresh}
              closed={() => show()}
            />
          )}
          {panel === "Channels" && channels && (
            <ChannelManager api={api} list={channels} adding={manageAdd} done={refresh} />
          )}
          {panel === "Pinned messages" && channels && channel && (
            <PinList
              key={channel.id}
              api={api}
              room={room.id}
              channel={channel}
              owner={room.owner}
              done={refresh}
            />
          )}
          {panel === "Channel topic" && channels && channel && (
            <TopicForm
              key={channel.id}
              api={api}
              room={room.id}
              channel={channel}
              done={() => {
                refresh();
                show();
              }}
            />
          )}
          {panel === "Help" && <Help />}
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
                  onFocus={(e) => e.currentTarget.select()}
                  onPaste={(e) => {
                    if (panel !== "Join a room") return;
                    const text = e.clipboardData.getData("text");
                    if (!looksLikeInvite(text)) return;
                    e.preventDefault();
                    type(inviteIn(text));
                    join(text);
                  }}
                  maxLength={panel === "Join a room" ? 4096 : 40}
                  placeholder={
                    panel === "Join a room"
                      ? "Paste the link you were sent"
                      : undefined
                  }
                />
              </label>
              {panel === "New room" && caps.lifetime && (
                <label>
                  Room ends
                  <select value={ends} onChange={(e) => setEnds(endPreset(e.target.value))}>
                    {END_PRESETS.map((p) => (
                      <option key={p.value} value={p.value}>
                        {p.value === "none" ? "No end (you end it)" : "After " + p.label}
                      </option>
                    ))}
                  </select>
                </label>
              )}
              <p>
                {panel === "Join a room"
                  ? "Paste the link and you’ll ask to join straight away. The host lets you in from their side."
                  : "We’ll copy a one-use link for you to send. You let in whoever asks with it."}
              </p>
              <button className="primary" disabled={busy || !input.trim()}>
                {panel === "Join a room"
                  ? "Ask to join"
                  : "Create and copy link"}
              </button>
            </form>
          )}
          {panel === "Share invite" && invite && (
            <>
              <label>
                Invite link
                <input
                  readOnly
                  value={invite.link}
                  onFocus={(e) => e.currentTarget.select()}
                />
              </label>
              <p role="status">
                {copied ? "Link copied. " : ""}Send it privately to the person
                you want. They open it in any browser, or paste it into Pigeon,
                and you let them in here. It works once.
              </p>
              <InviteDetails
                key={invite.room}
                api={api}
                invite={invite}
                choose={caps.inviteExpiry}
                me={data.rooms.find((r) => r.mine)?.mine}
                replaced={(next) => {
                  reveal(next);
                  mark(false);
                }}
              />
              <div className="row">
                <button
                  className={copied ? undefined : "primary"}
                  onClick={async () => {
                    try {
                      await navigator.clipboard.writeText(invite.link);
                      mark(true);
                    } catch {
                      warn("Select the invite above and copy it manually.");
                    }
                  }}
                >
                  {copied ? <Check /> : <Copy />}
                  {copied ? "Copied" : "Copy link"}
                </button>
                {"share" in navigator && (
                  <button
                    onClick={() =>
                      navigator
                        .share({ title: "Join my Pigeon room", url: invite.link })
                        .catch(() => undefined)
                    }
                  >
                    <Share2 />
                    Share…
                  </button>
                )}
                <button onClick={() => show()}>Done</button>
              </div>
            </>
          )}
          {error && <p role="alert">{error}</p>}
        </Sheet>
      )}
    </div>
  );
}
