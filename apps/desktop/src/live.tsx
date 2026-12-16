// Live browser rooms have their own entry point. No native or demo adapter.
import { useState, useRef, useEffect, useLayoutEffect } from "react";
import {
  Hash,
  LogOut,
  Send,
  ShieldCheck,
  ArrowRight,
  Plus,
} from "lucide-react";
import { Carrier } from "./carrier.tsx";
import { Select } from "./ui/components.tsx";
import { usePigeonMentions } from "./pigeon-mentions.tsx";
import { useEmoji } from "./emoji.tsx";
import { bodyOk } from "./message.ts";
import "./style.css";
import "./paired.css";
import "./live.css";
import {
  PigeonRoomProfile,
  type RoomPigeonProfile,
} from "./pigeon-room-profile.tsx";
import { BackgroundPigeon } from "./pigeon-background.tsx";
import { PigeonRequest, companion } from "./pigeon-request.tsx";
import type { Address } from "./hosted.ts";
type Member = { id: string; name: string };
type SendMessage = (body: string, address?: Address) => Promise<boolean>;

type Mode = "Tab room" | "Server room" | "Relay room";
type Role = "host" | "guest";
type State = {
  roomId?: string;
  phase: "starting" | "waiting" | "verify" | "open" | "closed" | "blocked";
  pin: string;
  code: string;
  expires: number | null;
  count?: number;
  review?: string | null;
  humanOnly?: boolean;
  selfId?: string;
  members?: Member[];
  messages: (Address & {
    id?: string;
    authorId?: string;
    createdAt?: number;
    mine: boolean;
    body: string;
    delivered: boolean;
    sender?: string;
  })[];
  sending: boolean;
};
type Session = {
  verify: (pin: string) => void;
  send: (body: string, address?: Address) => void | Promise<void>;
  close: () => void | Promise<void>;
  deny?: () => void | Promise<void>;
  end?: () => void | Promise<void>;
};

function Secret({
  label,
  value,
  change,
}: {
  label: string;
  value: string;
  change?: (s: string) => void;
}) {
  return (
    <label>
      {label}
      <input
        readOnly={!change}
        autoComplete="off"
        autoCapitalize="off"
        spellCheck={false}
        value={value}
        maxLength={label === "Invite code" ? 184 : 65}
        onChange={(e) => change?.(e.target.value.trim())}
        onFocus={(e) => {
          if (!change) e.currentTarget.select();
        }}
      />
    </label>
  );
}

export function inviteMode(value: string): Mode | null {
  if (/^(?:relay02|human02)(?:\.[\w-]{43}){4}$/.test(value))
    return "Relay room";
  if (/^[\w-]{43}(?:\.[\w-]{43}){2}$/.test(value)) return "Tab room";
  if (/^pigeon1(?:\.[\w-]{43}){4}$/.test(value)) return "Server room";
  return null;
}

function Invite({ code }: { code: string }) {
  const [notice, note] = useState("");
  async function copy() {
    if (!inviteMode(code)) return;
    try {
      await navigator.clipboard.writeText(
        location.origin + location.pathname + "#join=" + code,
      );
      note(
        inviteMode(code) === "Relay room"
          ? "Link copied. Share privately with one guest."
          : "Link copied. Share privately with the other window on this computer.",
      );
    } catch {
      note("Clipboard unavailable. Reveal and copy the code manually.");
    }
  }
  const [visible, reveal] = useState(false);
  useEffect(() => {
    if (!visible) return;
    const timer = setTimeout(() => reveal(false), 30000);
    return () => clearTimeout(timer);
  }, [visible]);
  return (
    <div className="live-invite">
      {visible && <Secret label="Invite code" value={code} />}
      <button onClick={() => reveal(!visible)}>
        {visible ? "Hide invite" : "Reveal invite"}
      </button>
      <button onClick={() => void copy()}>Copy invite link</button>
      {notice && <small role="status">{notice}</small>}
      <small>
        Single use · Up to two minutes. The link contains a secret. Keep it
        private and check pins separately.
      </small>
    </div>
  );
}

function Check({
  owner,
  verify,
  deny,
}: {
  owner: boolean;
  verify: (s: string) => void;
  deny: () => void;
}) {
  const [pin, set] = useState("");
  return (
    <form onSubmit={(e) => e.preventDefault()}>
      <p>
        Check the full public pin directly with the other person. Don’t trust a
        pin sent alongside the invite.
      </p>
      <Secret
        label={owner ? "Guest pin" : "Host pin"}
        value={pin}
        change={set}
      />
      <div className="pair-buttons">
        <button type="button" onClick={deny}>
          Decline
        </button>
        <button
          type="button"
          className="primary"
          onClick={() => {
            set("");
            verify(pin);
          }}
          disabled={!/^[0-9a-f]{64}$/.test(pin)}
        >
          {owner ? "Approve guest" : "Verify host"}
        </button>
      </div>
    </form>
  );
}

function Compose({
  disabled,
  send,
  members,
}: {
  disabled: boolean;
  send: SendMessage;
  members?: Member[];
}) {
  const [target, pick] = useState("");
  const [draft, set] = useState("");
  const field = useRef<HTMLTextAreaElement>(null);
  const emoji = useEmoji(field, draft, set);
  const caret = useRef<number | null>(null);
  const mention = usePigeonMentions(
    disabled ? undefined : members,
    draft,
    (id, body, cursor) => {
      pick(id);
      set(body);
      caret.current = cursor;
    },
  );
  useLayoutEffect(() => {
    if (caret.current === null) return;
    field.current?.focus();
    field.current?.setSelectionRange(caret.current, caret.current);
    caret.current = null;
  }, [draft]);
  function closeSuggestions() {
    emoji.close();
    mention.close();
  }
  const missing = !!target && !members?.some((m) => m.id === target);
  const tooLong = !!target && new TextEncoder().encode(draft).length > 1000;
  const ready = !disabled && !missing && !tooLong && bodyOk(draft);
  async function submit() {
    if (!ready) return;
    if (await send(draft, target ? { targetId: target } : undefined)) {
      set((s) => (s === draft ? "" : s));
      pick("");
    }
    field.current?.focus();
  }
  return (
    <div className="pair-compose">
      {members && (
        <div className="ask-pigeon">
          <Select
            label="Ask a pigeon"
            value={target}
            options={[
              { value: "", label: "@ Ask a pigeon" },
              ...(missing
                ? [{ value: target, label: "Member left", disabled: true }]
                : []),
              ...members.map((m) => ({
                value: m.id,
                label:
                  "@" +
                  m.name +
                  (members.some((x) => x.name === m.name && x.id !== m.id)
                    ? " · " + m.id.slice(0, 8)
                    : ""),
              })),
            ]}
            onChange={(v) => {
              pick(v);
              field.current?.focus();
            }}
          />
          <small>
            {missing
              ? "Choose another person or clear the request."
              : tooLong
                ? "Questions can be up to 1,000 UTF-8 bytes."
                : target
                  ? "Visible to everyone · Owner approval required"
                  : "Type @ to ask a teammate’s agent"}
          </small>
        </div>
      )}
      {draft.trim() && !bodyOk(draft) && (
        <small role="alert">
          Use up to 16 lines and 4,096 UTF-8 bytes without control characters.
        </small>
      )}
      {mention.menu || emoji.menu}
      <div className="pair-entry">
        <textarea
          aria-label="Message #general"
          placeholder="Message #general"
          ref={field}
          value={draft}
          maxLength={4097}
          rows={Math.min(4, draft.split("\n", 4).length)}
          autoComplete="off"
          spellCheck={false}
          aria-autocomplete="list"
          aria-controls={mention.controls ?? emoji.controls}
          aria-activedescendant={mention.selected ?? emoji.selected}
          onBlur={closeSuggestions}
          onClick={closeSuggestions}
          onChange={(e) => {
            mention.change(e);
            if (!emoji.change(e)) set(e.target.value.replace(/\r\n?/g, "\n"));
          }}
          onKeyDown={(e) => {
            if (
              e.nativeEvent.isComposing ||
              e.keyCode === 229 ||
              mention.key(e) ||
              emoji.key(e)
            )
              return;
            if (e.key === "Enter" && !e.shiftKey) {
              e.preventDefault();
              void submit();
            }
          }}
        />
        <button
          className="primary"
          disabled={!ready}
          aria-label="Send"
          onClick={() => void submit()}
        >
          <Send />
        </button>
      </div>
      <small id="draft-help">
        {disabled
          ? "Waiting for the room…"
          : "Enter sends · Shift+Enter adds a line · Type :wave: for 👋"}
      </small>
    </div>
  );
}

function Messages({
  state,
  owner,
  server,
  relay,
  send,
  paused,
  roomProfile,
}: {
  paused: boolean;
  roomProfile: RoomPigeonProfile;
  send: SendMessage;
  state: State;
  owner: boolean;
  server: boolean;
  relay: boolean;
}) {
  const log = useRef<HTMLDivElement>(null);
  // A capability cannot outlive this room; pausing also unmounts all active drafts.
  const [activation, remember] = useState("");
  useLayoutEffect(() => {
    if (paused) remember("");
  }, [paused]);
  const sticky = useRef(true);
  const [unread, notify] = useState(false);
  const last = state.messages.at(-1);
  const roster = new Map(state.members?.map((m) => [m.id, m.name]));
  const duplicate = (id?: string) =>
    id && state.members?.some((m) => m.id !== id && m.name === roster.get(id));
  const answered = new Set(
    state.messages.filter((m) => m.origin === "pigeon").map((m) => m.replyTo),
  );
  function bottom() {
    if (log.current) log.current.scrollTop = log.current.scrollHeight;
    sticky.current = true;
    notify(false);
  }
  useLayoutEffect(() => {
    if (sticky.current || last?.mine) bottom();
    else notify(true);
  }, [last?.body, last?.mine, state.messages.length]);
  return (
    <>
      <div
        ref={log}
        role="log"
        aria-label="Conversation"
        className="pair-log"
        tabIndex={0}
        onScroll={(e) => {
          const el = e.currentTarget;
          sticky.current =
            el.scrollHeight - el.scrollTop - el.clientHeight < 42;
          if (sticky.current) notify(false);
        }}
      >
        {!state.messages.length && (
          <div className="pair-empty">
            <h2>Start the conversation</h2>
            <p>
              Messages stay in this session. Closing the tab loses your access.
            </p>
          </div>
        )}
        {state.messages.map((m, i) => {
          const author = m.mine
            ? "You"
            : m.sender || (owner ? "Guest" : "Host");
          return (
            <article
              key={m.id ?? i}
              aria-label={m.origin === "pigeon" ? author + " · pigeon" : author}
            >
              <span aria-hidden="true">{author[0]}</span>
              <strong>
                {author}
                {duplicate(m.authorId) && " · " + m.authorId?.slice(0, 8)}
                {m.origin === "pigeon" && (
                  <em className="pigeon-tag"> · pigeon</em>
                )}
              </strong>
              {m.targetId && (
                <small>
                  Asked @{roster.get(m.targetId) ?? "former member"}’s pigeon
                </small>
              )}
              {m.replyTo && (
                <small>
                  In reply to:{" "}
                  {state.messages
                    .find((x) => x.id === m.replyTo)
                    ?.body.slice(0, 100) ?? "Earlier question"}
                </small>
              )}
              <div dir="auto">{m.body}</div>
              {relay &&
                state.humanOnly === false &&
                m.id &&
                m.authorId &&
                m.createdAt &&
                !m.mine &&
                m.origin === "human" &&
                m.targetId &&
                m.targetId === state.selfId &&
                !answered.has(m.id) &&
                (paused ? (
                  <small>Pigeon paused</small>
                ) : state.phase === "open" &&
                  roster.has(m.authorId) &&
                  state.messages.length - i <= 40 ? (
                  <PigeonRequest
                    roomProfile={roomProfile}
                    key={Array.from(roster.keys()).sort().join(".")}
                    activation={activation}
                    remember={remember}
                    question={m.body}
                    deadline={m.createdAt + 900000}
                    disabled={state.sending}
                    reply={(body) =>
                      send(body, { origin: "pigeon", replyTo: m.id })
                    }
                  />
                ) : (
                  <small>Request unavailable</small>
                ))}
              {m.mine && (
                <small>
                  {relay
                    ? "Sent to relay"
                    : m.delivered
                      ? server
                        ? "Sent"
                        : "Delivered"
                      : state.sending
                        ? "Sending"
                        : "Unconfirmed"}
                </small>
              )}
            </article>
          );
        })}
      </div>
      {unread && <button onClick={bottom}>Jump to latest</button>}
    </>
  );
}

type Start = (
  role: Role,
  code: string,
  notify: (next: State) => void,
  name?: string,
  humanOnly?: boolean,
) => Promise<Session>;

// Entrypoints inject only their own transports. A link cannot enable another
// room type or specify a destination for any API call.
export function Live({
  takeCode,
  startSession,
  relayOrigin,
}: {
  takeCode: () => string;
  startSession: (mode: Mode) => Start;
  relayOrigin?: string;
}) {
  const relay = !!relayOrigin;
  const initialMode = relay ? "Relay room" : null;
  const [paused, pause] = useState(false);
  const [roomProfile, setRoomProfile] = useState<RoomPigeonProfile>({});
  const [name, rename] = useState("");
  const display = name.trim().normalize("NFC");
  const validName =
    !relay ||
    !display ||
    /^(?=.{1,32}$)[\p{L}\p{N}][\p{L}\p{M}\p{N} ._'-]*$/u.test(display);
  const [code, edit] = useState(takeCode);
  const [mode, choose] = useState<Mode | null>(
    () => initialMode ?? inviteMode(code),
  );
  const [joining, join] = useState(!!code);
  const [humans, setHumans] = useState(false);
  const humanSetup = joining ? code.startsWith("human02.") : humans;
  const [owner, host] = useState(false);
  const [state, show] = useState<State | null>(null);
  const [error, warn] = useState("");
  const [confirm, ask] = useState<"leave" | "end" | null>(null);
  const [now, tick] = useState(Date.now);
  const session = useRef<Session | null>(null),
    version = useRef(0);
  const dialog = useRef<HTMLDialogElement>(null);
  const sending = useRef(false);
  const server = relay || mode === "Server room";
  const ended = state?.phase === "blocked" || state?.phase === "closed";
  const review = state?.phase === "verify";
  const expires = state?.expires ? state.expires * 1000 : null;
  const expired = !!expires && now >= expires;
  const chat =
    state?.phase === "open" ||
    (review && owner && server && (state?.count ?? 0) > 1);
  function stop(end = false) {
    setRoomProfile({});
    version.current++;
    sending.current = false;
    const active = session.current;
    session.current = null;
    if (active) {
      try {
        void Promise.resolve(
          end && active.end ? active.end() : active.close(),
        ).catch(() => {});
      } catch {
        /* local state is discarded regardless */
      }
    }
  }
  function reset(end = false) {
    stop(end);
    pause(false);
    setHumans(false);
    ask(null);
    edit("");
    join(false);
    show(null);
    choose(initialMode);
    warn("");
  }
  useEffect(() => {
    const hide = () => reset();
    window.addEventListener("pagehide", hide);
    return () => {
      window.removeEventListener("pagehide", hide);
      stop();
    };
  }, []);
  useEffect(() => {
    if (!expires) return;
    tick(Date.now());
    const id = setInterval(() => tick(Date.now()), 1000);
    return () => clearInterval(id);
  }, [expires]);
  useEffect(() => {
    if (ended || expired) stop();
  }, [ended, expired]);
  useEffect(() => {
    if (confirm) dialog.current?.showModal();
    else dialog.current?.close();
  }, [confirm]);
  async function start(role: Role) {
    if (state || !mode || !validName) return;
    const seq = ++version.current;
    host(role === "host");
    join(false);
    edit("");
    warn("");
    tick(Date.now());
    show({
      phase: "starting",
      messages: [],
      pin: "",
      code: "",
      expires: null,
      sending: false,
    });
    try {
      const active = await startSession(mode)(
        role,
        role === "host" ? "" : code,
        (next: State) => {
          if (seq === version.current)
            show({ ...next, messages: [...next.messages] });
        },
        relay && display ? display : undefined,
        relay && role === "host" ? humans : undefined,
      );
      if (seq !== version.current) {
        await active.close();
        return;
      }
      session.current = active;
    } catch {
      if (seq === version.current) {
        stop();
        show(null);
        warn(
          relay
            ? "Unable to start. Check your connection and ask the host for a fresh invite if needed."
            : "Unable to start. Check the invite, room type and local service.",
        );
        if (relay && role === "guest") join(true);
      }
    }
  }
  function verify(pin: string) {
    warn("");
    try {
      if (!session.current) throw Error();
      session.current.verify(pin);
    } catch {
      warn("Pin not verified. Check directly with the other person.");
    }
  }
  async function deny() {
    if (!owner || !session.current?.deny) {
      reset();
      return;
    }
    try {
      await session.current.deny();
    } catch {
      warn("Could not decline the request.");
    }
  }
  async function send(body: string, address?: Address) {
    const active = session.current,
      seq = version.current;
    if (
      !active ||
      state?.phase !== "open" ||
      sending.current ||
      state.sending ||
      (expires !== null && Date.now() >= expires)
    )
      return false;
    sending.current = true;
    warn("");
    try {
      await active.send(body, address);
      return seq === version.current;
    } catch {
      if (seq === version.current)
        warn(
          relay
            ? "Sending could not be confirmed. Check before retrying."
            : "Not sent. Check the room before retrying.",
        );
      return false;
    } finally {
      if (seq === version.current) sending.current = false;
    }
  }
  const check =
    state && review ? (
      <Check
        key={state.review ?? "pair"}
        owner={owner}
        verify={verify}
        deny={() => void deny()}
      />
    ) : null;
  const pin = state?.pin ? <Secret label="Your pin" value={state.pin} /> : null;
  const expiry = expires ? (
    <small title={new Date(expires).toLocaleString()}>
      {Math.max(0, Math.ceil((expires - now) / 60000))} min left
    </small>
  ) : null;
  return (
    <div className={relay ? "app paired live relay" : "app paired live"}>
      {error && (
        <div role="alert">
          {error}
          <button onClick={() => warn("")}>Dismiss</button>
        </div>
      )}
      {state && chat && !expired && !ended ? (
        <main className="pair-room">
          <header className="pair-header">
            <Carrier />
            <h1>
              <Hash />
              general
            </h1>
            {expiry}
            <div className="pair-buttons">
              {owner && server && (
                <button onClick={() => ask("end")}>End room</button>
              )}
              {!(owner && relay) && (
                <button onClick={() => ask("leave")}>
                  <LogOut />
                  Leave
                </button>
              )}
            </div>
          </header>
          <div className="pair-scope">
            <ShieldCheck />
            {mode} · {server ? state.count + " approved" : "Direct WebRTC"} ·
            {relay
              ? owner
                ? "You’re hosting · Keep this tab open"
                : "Ends when the host leaves"
              : "Local experiment"}
          </div>
          {relay && state.humanOnly && (
            <div className="pigeon-mode">
              <small>
                Human-only room · Agent requests disabled for everyone
              </small>
            </div>
          )}
          {relay && state.humanOnly === false && companion && (
            <div className="pigeon-mode">
              <small>
                {paused ? "Human chat only" : "Pigeon · Ask before each draft"}
              </small>
              <button onClick={() => pause(!paused)}>
                {paused ? "Resume pigeon" : "Pause pigeon"}
              </button>
            </div>
          )}
          {server && owner && (
            <section className="live-tools pair-intro">
              {review ? (
                <>
                  {pin}
                  {check}
                </>
              ) : (
                <details>
                  <summary>Invite a guest</summary>
                  {pin}
                  {state.code && <Invite key={state.code} code={state.code} />}
                </details>
              )}
            </section>
          )}
          {relay && companion && !state.humanOnly && (
            <BackgroundPigeon state={state} paused={paused} send={send} />
          )}
          {relay && companion && !paused && state.humanOnly === false && (
            <PigeonRoomProfile
              key={state.roomId}
              profile={roomProfile}
              apply={setRoomProfile}
            />
          )}
          <Messages
            roomProfile={roomProfile}
            state={state}
            owner={owner}
            server={server}
            relay={relay}
            send={send}
            paused={paused}
          />
          <Compose
            disabled={state.sending || review}
            send={send}
            members={
              relay && state.humanOnly === false
                ? state.members?.filter((m) => m.id !== state.selfId)
                : undefined
            }
          />
          <dialog
            ref={dialog}
            aria-labelledby="live-confirm"
            onCancel={() => ask(null)}
          >
            <h2 id="live-confirm">
              {confirm === "end"
                ? "End this room for everyone?"
                : "Leave this room?"}
            </h2>
            <p>
              {owner && relay
                ? "Everyone will lose access. If the relay is unreachable, the room ends when the host connection times out."
                : owner
                  ? server && confirm !== "end"
                    ? "Other approved members can continue while connected. You cannot rejoin as host."
                    : "This requests an end for everyone. If unreachable, other guests may continue while connected."
                  : "You’ll need a new approval to return."}{" "}
              Copies already received cannot be erased.
            </p>
            <div className="pair-buttons">
              <button onClick={() => ask(null)}>Cancel</button>
              <button onClick={() => reset(confirm === "end")}>
                {confirm === "end" ? "End room for everyone" : "Leave room"}
              </button>
            </div>
          </dialog>
        </main>
      ) : (
        <main className="pair-welcome">
          <div className="pair-intro">
            <div className="pair-brand">
              <Carrier labelled /> Pigeon{" "}
              <small>{relay ? "Relay preview" : "Local experiment"}</small>
            </div>
            {expired || ended ? (
              <>
                <h1>
                  {expired
                    ? "Room expired"
                    : state?.phase === "blocked"
                      ? "Connection blocked"
                      : "Room closed"}
                </h1>
                <p>
                  {relay
                    ? "Access ended. The host must stay connected. Ask for a new invite and check both pins before rejoining."
                    : "Access ended. Check the invitation and both pins before trying again."}
                </p>
                <button onClick={() => reset()}>Start over</button>
              </>
            ) : !mode ? (
              <>
                <h1>Where should the room live?</h1>
                <p>
                  Try two windows on this computer. No agents, no accounts. Use
                  sample data.
                </p>
                <button
                  className="live-choice"
                  onClick={() => choose("Tab room")}
                >
                  Tab room
                  <ArrowRight />
                </button>
                <small>
                  Two people over WebRTC. Keep the host tab open. Local
                  signaling. WebRTC may reveal network addresses to the other
                  person.
                </small>
                <button
                  className="live-choice"
                  onClick={() => choose("Server room")}
                >
                  Server room
                  <ArrowRight />
                </button>
                <small>
                  The local service holds encrypted messages in memory. Approved
                  guests can stay after the host leaves.
                </small>
              </>
            ) : !state ? (
              <>
                {relay ? (
                  <>
                    <h1>
                      {joining ? "Join a room" : "Host a room in this tab"}
                    </h1>
                    <p>
                      The host approves each guest and forwards the
                      conversation. The room stays open while the host tab is
                      awake and connected.
                    </p>
                    <label>
                      Display name
                      <input
                        aria-label="Display name"
                        autoComplete="off"
                        value={name}
                        placeholder={joining ? "Guest" : "Host"}
                        onChange={(e) => rename(e.target.value)}
                      />
                    </label>
                    {!validName && (
                      <small role="alert">
                        Use up to 32 characters, starting with a letter or
                        number.
                      </small>
                    )}
                    {!joining && (
                      <label className="pigeon-switch">
                        <input
                          type="checkbox"
                          checked={humans}
                          onChange={(e) => setHumans(e.target.checked)}
                        />
                        Human-only room
                      </label>
                    )}
                    <p>
                      {humanSetup
                        ? "Agent requests are disabled for everyone for the entire room."
                        : "Chat without AI or select a teammate to ask their pigeon. Only the owner can approve a reply."}
                    </p>
                    {!humanSetup && companion && (
                      <label className="pigeon-switch">
                        <input
                          type="checkbox"
                          checked={paused}
                          onChange={(e) => pause(e.target.checked)}
                        />{" "}
                        Human chat only on this device
                      </label>
                    )}
                    <div className="relay-route">
                      <ShieldCheck aria-hidden />
                      <div>
                        <small>Encrypted messages via</small>
                        <strong>{relayOrigin}</strong>
                      </div>
                    </div>
                    <small>
                      The relay can see connection details and timing. Check
                      pins separately. Reloading loses your access.
                    </small>
                  </>
                ) : (
                  <>
                    <h1>{mode}</h1>
                    <p>
                      Check pins directly with each other. Reloading loses your
                      access.{" "}
                      {!server &&
                        "WebRTC may share network addresses with your peer."}
                    </p>
                  </>
                )}
                {joining ? (
                  <form
                    onSubmit={(e) => {
                      e.preventDefault();
                      if (inviteMode(code) === mode) void start("guest");
                    }}
                  >
                    <Secret label="Invite code" value={code} change={edit} />
                    {code && inviteMode(code) !== mode && (
                      <small role="alert">
                        Check the room type and paste the complete invite code,
                        not the link.
                      </small>
                    )}
                    <div className="pair-buttons">
                      <button
                        type="button"
                        onClick={() => {
                          join(false);
                          edit("");
                        }}
                      >
                        Back
                      </button>
                      <button
                        className="primary"
                        disabled={!validName || inviteMode(code) !== mode}
                      >
                        Request to join
                      </button>
                    </div>
                  </form>
                ) : (
                  <>
                    <div className="pair-buttons">
                      <button
                        className="primary"
                        disabled={!validName}
                        onClick={() => void start("host")}
                      >
                        <Plus />
                        Create a room
                      </button>
                      <button onClick={() => join(true)}>Join a room</button>
                    </div>
                    {!relay && <button onClick={() => reset()}>Back</button>}
                  </>
                )}
              </>
            ) : (
              <>
                <h1>
                  {review
                    ? owner
                      ? "Verify your guest"
                      : "Verify the host"
                    : state.phase === "starting"
                      ? "Preparing the room…"
                      : owner
                        ? "Waiting for a guest"
                        : server && state.count === 1
                          ? "No other members connected"
                          : "Waiting for approval"}
                </h1>
                {expiry}
                {relay && owner && (
                  <p>
                    Keep this tab open. Closing it ends the room for everyone.
                  </p>
                )}
                {owner && state.code && !review && (
                  <Invite key={state.code} code={state.code} />
                )}
                {pin}
                {check}
                {!review && <button onClick={() => reset()}>Cancel</button>}
              </>
            )}
          </div>
        </main>
      )}
    </div>
  );
}
