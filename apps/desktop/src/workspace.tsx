import { useEffect, useRef, useState, type ReactNode } from "react";
import {
  Bird,
  Check,
  ChevronRight,
  CirclePlus,
  Copy,
  EllipsisVertical,
  Hash,
  Link,
  LockKeyhole,
  Menu,
  Settings2,
  Users,
  X,
} from "lucide-react";
import { Carrier } from "./carrier.tsx";
import { ChatHistory, WriteMessage } from "./room-view.tsx";
import { Agents, MyPigeon, RequestReview } from "./agent-view.tsx";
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
import {
  initials,
  type API,
  type Inbox,
  type Message,
  type Room,
} from "./view-api.ts";
import "./workspace.css";
import "./rooms.css";

type Panel =
  | "New room"
  | "Join a room"
  | "Your profile"
  | "Share invite"
  | "Room members"
  | "Your pigeon"
  | "Rooms"
  | "Requests"
  | "Room settings"
  | "Channels"
  | "Pinned messages"
  | "Channel topic";
type WorkspaceState = {
  name: string;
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

function note(state: Room["state"]) {
  switch (state) {
    case "declined":
      return "The host declined this profile’s request to join.";
    case "removed":
      return "You’re no longer a member of this room.";
    case "offline":
      return "Host offline. Pigeon will retry when they reconnect.";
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
  const [revision, tick] = useState(0);
  const refresh = () => tick((x) => x + 1);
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
        const readable = active.state === "open" || active.state === "offline";
        const filtered = caps.channels && active.id !== "local" && readable;
        const tail = { op: "tail", room: active.id, limit: 100 };
        const [rows, inbox, list] = await Promise.all([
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
          filtered
            ? api<Channels>({ op: "channels", room: active.id }).catch(() => undefined)
            : undefined,
        ]);
        if (!live) return;
        set({ name: current, rooms, room: active.id, rows, inbox, channels: list });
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
  function show(next?: Panel) {
    warn("");
    type(next === "Your profile" ? (data?.name ?? "") : "");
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
  const channel = room && currentChannel(data?.channels, channelId, room.id);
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
      warn(typeof reason === "string" ? reason : reason(errorCode(e)));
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
    }, "Couldn’t create an invite. Check your name and connection, then try again.");
  }
  function join() {
    if (!input.trim()) return;
    const facts = inviteFacts(input);
    // Same five minutes of grace the daemon allows for clock drift.
    if (facts?.expires && facts.expires + 300 < Date.now() / 1000) {
      warn("This invite has expired. Ask the host for a new link.");
      return;
    }
    void run(
      async () => {
        const res = await api<{ id: string }>({ op: "join", link: input.trim() });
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
              {ending && <small className="ends">{ending}</small>}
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
            {room.state === "pending" && (
              <JoinWaiting
                room={room}
                host={hosts[room.id]}
                cancel={caps.lifetime ? leavePending : undefined}
              />
            )}
            {note(room.state) && (
              <p className="state" role="status">
                {note(room.state)}
              </p>
            )}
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
                above={extras.above}
                tools={extras.tools}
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
      {panel && (
        <Sheet title={panel} close={() => show()}>
          {panel === "Rooms" && <div className="nav">{nav}</div>}
          {panel === "Room members" && people}
          {panel === "Your profile" && nameForm}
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
              <button className="primary" disabled={busy || !input.trim()}>
                {panel === "Join a room"
                  ? "Request to join"
                  : "Create and invite"}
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
              <p>
                Send this privately. You’ll approve the person who opens it.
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
              <button
                className="primary"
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
            </>
          )}
          {error && <p role="alert">{error}</p>}
        </Sheet>
      )}
    </div>
  );
}
