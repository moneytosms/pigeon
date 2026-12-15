import { useEffect, useRef, useState, type ReactNode } from "react";
import {
  Bird,
  Check,
  ChevronRight,
  CircleHelp,
  CirclePlus,
  Copy,
  Hash,
  Link,
  LockKeyhole,
  Menu,
  Settings2,
  Share2,
  Users,
  X,
} from "lucide-react";
import { defaultRoomName, inviteIn, looksLikeInvite } from "./invite-text.ts";
import { Carrier } from "./carrier.tsx";
import { ChatHistory, WriteMessage } from "./room-view.tsx";
import { Agents, MyPigeon, RequestReview } from "./agent-view.tsx";
import { Help } from "./help.tsx";
import { focusComposer, stepRoom, useShortcuts } from "./shortcuts.ts";
import {
  initials,
  type API,
  type Inbox,
  type Message,
  type Room,
} from "./view-api.ts";
import "./workspace.css";

type Panel =
  | "New room"
  | "Join a room"
  | "Your profile"
  | "Share invite"
  | "Room members"
  | "Your pigeon"
  | "Rooms"
  | "Requests"
  | "Help";
type WorkspaceState = {
  name: string;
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

const sheets = {
  requests: "Requests",
  "new-room": "New room",
  "join-room": "Join a room",
  help: "Help",
} as const satisfies Record<string, Panel>;

function note(state: Room["state"]) {
  switch (state) {
    case "pending":
      return "Waiting for the host to approve you. Keep this window open.";
    case "declined":
      return "The host declined this profile’s request to join.";
    case "removed":
      return "You’re no longer a member of this room.";
    case "offline":
      return "Host offline. Pigeon will retry when they reconnect.";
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
  useEffect(() => {
    let live = true,
      timer = 0;
    async function read() {
      try {
        const status = await api<{ name: string }>({ op: "status" });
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
        const [rows, inbox] = await Promise.all([
          current && (active.state === "open" || active.state === "offline")
            ? api<Message[]>({ op: "tail", room: active.id, limit: 100 })
            : [],
          current ? api<Inbox[]>({ op: "ask_inbox" }) : [],
        ]);
        if (!live) return;
        set({ name: current, rooms, room: active.id, rows, inbox });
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
    reveal("");
    open(next);
  }
  function go(id: string) {
    select(id);
    solo(false);
    show();
  }
  const room = data?.rooms.find((r) => r.id === data.room);
  useShortcuts((action) => {
    if (!data?.name || !room) return;
    if (action === "previous-room" || action === "next-room") {
      const ids = data.rooms.map((r) => r.id);
      go(stepRoom(ids, room.id, action === "next-room" ? 1 : -1));
    } else if (action === "focus-composer") focusComposer();
    else show(sheets[action]);
  });
  async function run(action: () => Promise<void>, reason: string) {
    if (busy) return;
    pending(true);
    warn("");
    try {
      await action();
      refresh();
    } catch {
      warn(reason);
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
    void run(async () => {
      const res = await api<{ id: string }>({ op: "join", link });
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
  const waitingElsewhere = data.rooms.filter(
    (r) => r.owner && r.id !== room.id && r.pending.length > 0,
  );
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
        {data.rooms.map((r) => (
          <button
            key={r.id}
            onClick={() => go(r.id)}
            aria-current={!agents && room.id === r.id}
          >
            <Hash />
            <span dir="auto">{r.name}</span>
            {r.pending.length > 0 && <b>{r.pending.length}</b>}
          </button>
        ))}
      </nav>
      <button onClick={() => show("Join a room")}>
        <Link />
        Join a room
      </button>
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
            {note(room.state) && (
              <p className="state" role="status">
                {note(room.state)}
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
      {panel && (
        <Sheet title={panel} close={() => show()}>
          {panel === "Rooms" && <div className="nav">{nav}</div>}
          {panel === "Room members" && people}
          {panel === "Your profile" && nameForm}
          {panel === "Your pigeon" && (
            <MyPigeon key={room.id} api={api} room={room} />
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
              <p role="status">
                {copied ? "Link copied. " : ""}Send it privately to the person
                you want. They open it in any browser, or paste it into Pigeon,
                and you let them in here. It works once.
              </p>
              <div className="row">
                <button
                  className={copied ? undefined : "primary"}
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
                {"share" in navigator && (
                  <button
                    onClick={() =>
                      navigator
                        .share({ title: "Join my Pigeon room", url: invite })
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
