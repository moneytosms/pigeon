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
import { useEmoji } from "./emoji.tsx";
import { bodyOk } from "./message.ts";
import "./style.css";
import "./paired.css";
import "./live.css";

type Mode = "Tab room" | "Server room" | "Relay room";
type Role = "host" | "guest";
type State = {
  phase: "starting" | "waiting" | "verify" | "open" | "closed" | "blocked";
  pin: string;
  code: string;
  expires: number | null;
  count?: number;
  review?: string | null;
  messages: {
    mine: boolean;
    body: string;
    delivered: boolean;
    sender?: string;
  }[];
  sending: boolean;
};
type Session = {
  verify: (pin: string) => void;
  send: (body: string) => void | Promise<void>;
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
  if (/^relay01(?:\.[\w-]{43}){4}$/.test(value)) return "Relay room";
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
}: {
  disabled: boolean;
  send: (s: string) => Promise<boolean>;
}) {
  const [draft, set] = useState("");
  const field = useRef<HTMLTextAreaElement>(null);
  const emoji = useEmoji(field, draft, set);
  const ready = !disabled && bodyOk(draft);
  async function submit() {
    if (!ready) return;
    if (await send(draft)) set((s) => (s === draft ? "" : s));
    field.current?.focus();
  }
  return (
    <div className="pair-compose">
      {draft.trim() && !bodyOk(draft) && (
        <small role="alert">
          Use up to 16 lines and 4,096 UTF-8 bytes without control characters.
        </small>
      )}
      {emoji.menu}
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
          aria-controls={emoji.controls}
          aria-activedescendant={emoji.selected}
          onBlur={emoji.close}
          onClick={emoji.close}
          onChange={(e) => {
            if (!emoji.change(e)) set(e.target.value.replace(/\r\n?/g, "\n"));
          }}
          onKeyDown={(e) => {
            if (e.nativeEvent.isComposing || e.keyCode === 229 || emoji.key(e))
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
}: {
  state: State;
  owner: boolean;
  server: boolean;
  relay: boolean;
}) {
  const log = useRef<HTMLDivElement>(null);
  const sticky = useRef(true);
  const [unread, notify] = useState(false);
  const last = state.messages.at(-1);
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
            <article key={i} aria-label={author}>
              <span aria-hidden="true">{author[0]}</span>
              <strong>{author}</strong>
              <div dir="auto">{m.body}</div>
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
  const [code, edit] = useState(takeCode);
  const [mode, choose] = useState<Mode | null>(
    () => initialMode ?? inviteMode(code),
  );
  const [joining, join] = useState(!!code);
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
    if (state || !mode) return;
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
  async function send(body: string) {
    const active = session.current,
      seq = version.current;
    if (
      !active ||
      state?.phase !== "open" ||
      sending.current ||
      state.sending ||
      !expires ||
      Date.now() >= expires
    )
      return false;
    sending.current = true;
    warn("");
    try {
      await active.send(body);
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
          <Messages state={state} owner={owner} server={server} relay={relay} />
          <Compose disabled={state.sending || review} send={send} />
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
                    ? "Other approved members can continue until expiry. You cannot rejoin as host."
                    : "This requests an end for everyone. If unreachable, other guests may continue until expiry."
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
                  guests can stay after the host leaves, until expiry.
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
                      conversation. Keep the host tab open and awake. Rooms last
                      up to 30 minutes.
                    </p>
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
                      Up to 30 minutes. Check pins directly with each other.
                      Reloading loses your access.{" "}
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
                        disabled={inviteMode(code) !== mode}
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
