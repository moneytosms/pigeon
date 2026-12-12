import { useEffect, useState, useRef, useLayoutEffect } from "react";
import {
  ArrowRight,
  Hash,
  LockKeyhole,
  LogOut,
  Plus,
  Send,
  ShieldCheck,
  Undo2,
} from "lucide-react";
import { useEmoji } from "./emoji.tsx";
import { Carrier } from "./carrier.tsx";
import {
  type Action,
  type Pair,
  bodyOk,
  codeOk,
  pinOk,
  relayed,
  request,
} from "./pair.ts";
import "./paired.css";

type Act = (action: Action) => Promise<boolean>;

function Field({
  name,
  value,
  change,
}: {
  name: string;
  value: string;
  change?: (s: string) => void;
}) {
  return (
    <label>
      {name}
      <input
        value={value}
        readOnly={!change}
        onFocus={(e) => {
          if (!change) e.target.select();
        }}
        onChange={(e) => change?.(e.target.value.trim())}
        autoComplete="off"
        autoCapitalize="off"
        maxLength={name === "Invite code" ? 1025 : 65}
        spellCheck={false}
      />
    </label>
  );
}

function Welcome({
  state,
  act,
  busy,
}: {
  state: Pair;
  act: Act;
  busy: boolean;
}) {
  const [join, setJoin] = useState(false);
  const [code, setCode] = useState("");
  const [pin, setPin] = useState("");
  const review = state.phase === "review";
  const [revealed, markRevealed] = useState(false);
  useEffect(() => {
    if (state.code) markRevealed(true);
  }, [state.code]);
  const panel = useRef<HTMLDivElement>(null);
  useEffect(() => {
    panel.current?.querySelector<HTMLElement>("input,button")?.focus();
  }, [join, !!state.code]);
  const cancel = () => void act({ type: "leave" });
  return (
    <main className="pair-welcome">
      <div className="pair-intro" ref={panel}>
        <div className="pair-brand">
          <Carrier labelled /> Pigeon
        </div>
        {state.phase === "idle" && !join ? (
          <>
            <h1>A private room for two.</h1>
            <p>
              {relayed
                ? "Connect two devices through the same Iroh relay. Both sides must use native relay mode, not a browser invite."
                : "Chat on this computer with someone you trust. One shared OS account, two windows. No agents."}
            </p>
            <div className="pair-buttons">
              <button
                className="primary"
                disabled={busy}
                onClick={() => void act({ type: "host" })}
              >
                <Plus />
                Create a room
              </button>
              <button disabled={busy} onClick={() => setJoin(true)}>
                Join a room
                <ArrowRight />
              </button>
            </div>
            <small>
              {relayed && "The relay sees network metadata. No agents. "}
              Keep both clients connected to renew automatically. Chat stays in memory.
            </small>
          </>
        ) : state.phase === "idle" || review ? (
          <>
            <h1>{review ? "Verify your guest" : "Join a room"}</h1>
            <p>
              {review
                ? "Enter the full pin from the guest’s window within 20 seconds. Decline unexpected requests."
                : relayed
                  ? "Paste the private native invite. Verify the full host pin over a different trusted channel."
                  : "Paste the private invite code. Verify the full host pin directly in the other window."}
            </p>
            <form
              onSubmit={(e) => {
                e.preventDefault();
                if (!busy && pinOk(pin) && (review || codeOk(code)))
                  void act(
                    review
                      ? { type: "approve", pin }
                      : { type: "join", code, pin },
                  );
              }}
            >
              {!review && (
                <Field name="Invite code" value={code} change={setCode} />
              )}
              <Field
                name={review ? "Guest pin" : "Host pin"}
                value={pin}
                change={setPin}
              />
              {((!review && code && !codeOk(code)) || (pin && !pinOk(pin))) && (
                <small>
                  Paste the complete lowercase code and 64-character pin.
                </small>
              )}
              <div className="pair-buttons">
                <button
                  type="button"
                  disabled={busy}
                  onClick={() => {
                    if (review) void act({ type: "deny" });
                    else {
                      setJoin(false);
                      setPin("");
                      setCode("");
                    }
                  }}
                >
                  {review ? "Decline" : "Back"}
                </button>
                <button
                  className="primary"
                  disabled={busy || !pinOk(pin) || (!review && !codeOk(code))}
                >
                  {review ? "Approve" : "Request to join"}
                </button>
              </div>
            </form>
          </>
        ) : (
          <>
            {state.phase === "hosting" ? (
              <>
                <h1>Invite one guest</h1>
                <p>
                  {relayed
                    ? "Share the code privately. On the other device, join through the same native relay. Exchange full pins separately."
                    : "Open another paired window on this account and choose Join a room. Keep the invite private."}{" "}
                  It expires in two minutes.
                </p>
                {state.code ? (
                  <Field name="Invite code" value={state.code} />
                ) : revealed ? (
                  <small>
                    Invite hidden. Cancel and create a new room if you need
                    another code.
                  </small>
                ) : (
                  <button
                    className="primary"
                    disabled={busy}
                    onClick={() => void act({ type: "reveal" })}
                  >
                    Reveal invite
                  </button>
                )}
                {state.pin && <Field name="Host pin" value={state.pin} />}
                <small>
                  Waiting for a join request. Select a field to copy it
                  manually.
                </small>
              </>
            ) : state.phase === "joining" ? (
              <>
                <h1>Waiting for approval</h1>
                <p>
                  {relayed
                    ? "Give this full pin to the host over a different trusted channel."
                    : "Show this pin directly to the host for verification."}
                </p>
                {state.pin && <Field name="Guest pin" value={state.pin} />}
              </>
            ) : state.phase === "blocked" ? (
              <>
                <h1>Room unavailable</h1>
                <p>
                  {relayed
                    ? "Check that both devices are online and using the same relay. Verify both pins again with a fresh native invite."
                    : "The invitation or room may have expired, been declined or closed. Start fresh with a new invitation."}
                </p>
              </>
            ) : (
              <h1>Preparing the room…</h1>
            )}
            <button disabled={busy} onClick={cancel}>
              {state.phase === "blocked" ? "Start over" : "Cancel"}
            </button>
          </>
        )}
      </div>
    </main>
  );
}

function Room({ state, act, busy }: { state: Pair; act: Act; busy: boolean }) {
  const [draft, edit] = useState("");
  const [confirm, setConfirm] = useState<"leave" | "revoke" | null>(null);
  const [unread, jump] = useState(false);
  const stick = useRef(true),
    log = useRef<HTMLDivElement>(null);
  const field = useRef<HTMLTextAreaElement>(null);
  const emoji = useEmoji(field, draft, edit);
  const dialog = useRef<HTMLDialogElement>(null);
  const other = state.owner ? "Guest" : "Host";
  const expires = state.expires! * 1000;
  const [now, tick] = useState(Date.now);
  useEffect(() => {
    field.current?.focus();
    const id = setInterval(() => tick(Date.now()), 1000);
    return () => clearInterval(id);
  }, []);
  const mins = Math.ceil((expires - now) / 60000);
  const latest = state.messages.at(-1);
  function bottom() {
    if (log.current) log.current.scrollTop = log.current.scrollHeight;
    stick.current = true;
    jump(false);
  }
  useLayoutEffect(() => {
    if (stick.current || latest?.mine) bottom();
    else jump(true);
  }, [latest?.body, latest?.mine, state.messages.length]);
  useEffect(() => {
    if (confirm) dialog.current?.showModal();
    else dialog.current?.close();
  }, [confirm]);
  const ready =
    bodyOk(draft) && !state.sending && !state.pending && !busy && mins > 0;
  async function submit() {
    if (!ready || Date.now() >= expires) return;
    if (await act({ type: "send", body: draft }))
      edit((prev) => (prev === draft ? "" : prev));
    field.current?.focus();
  }
  if (mins <= 0)
    return (
      <main className="pair-welcome">
        <div className="pair-intro">
          <h1>Room expired</h1>
          <button onClick={() => void act({ type: "leave" })}>
            Start over
          </button>
        </div>
      </main>
    );
  return (
    <main className="pair-room">
      <header className="pair-header">
        <Carrier />
        <h1>
          <Hash />
          general
        </h1>
        <small title={`Current lease: ${mins} min remaining. Renews while connected.`}>
          Auto-renewing
        </small>
        <div className="pair-buttons">
          {state.owner && (
            <button
              disabled={busy || state.sending}
              onClick={() => setConfirm("revoke")}
            >
              Revoke
            </button>
          )}
          <button disabled={busy} onClick={() => setConfirm("leave")}>
            <LogOut />
            Leave
          </button>
        </div>
      </header>
      <div className="pair-scope">
        <ShieldCheck />
        {relayed
          ? "Verified pair · Encrypted via Iroh relay · No agents"
          : "Verified pair · Encrypted on this computer · No agents"}
      </div>
      <div
        ref={log}
        className="pair-log"
        role="log"
        aria-label="Conversation"
        tabIndex={0}
        onScroll={(e) => {
          const el = e.currentTarget;
          stick.current = el.scrollHeight - el.scrollTop - el.clientHeight < 45;
          if (stick.current) jump(false);
        }}
      >
        {!state.messages.length && (
          <div className="pair-empty">
            <LockKeyhole />
            <h2>Start the conversation</h2>
            <p>
              You’re the {state.owner ? "host" : "guest"}. Only the two of you
              can send messages.
            </p>
          </div>
        )}
        {state.messages.length === 40 && <small>Latest 40 messages</small>}
        {state.messages.map((m, i) => {
          const author = m.mine ? "You" : other;
          const group = i > 0 && m.mine === state.messages[i - 1].mine;
          return (
            <article
              key={i}
              aria-label={author}
              className={group ? "pair-group" : ""}
            >
              {!group && (
                <>
                  <span aria-hidden="true">{author[0]}</span>
                  <strong>{author}</strong>
                </>
              )}
              <div dir="auto">{m.body}</div>
              {m.mine && (
                <small title="The peer accepted this message for this session. It may exist only in memory.">
                  {m.delivered
                    ? "Delivered"
                    : state.sending
                      ? "Sending"
                      : "Pending"}
                </small>
              )}
            </article>
          );
        })}
      </div>
      <div className="pair-compose">
        {unread && <button onClick={bottom}>Jump to latest</button>}
        {!!state.pending && (
          <div role="status">
            Pending receipt. Retry before sending another message.
            <button
              disabled={busy || state.sending}
              onClick={() => void act({ type: "retry" })}
            >
              <Undo2 />
              Retry
            </button>
          </div>
        )}
        {draft.trim() && !bodyOk(draft) && (
          <small role="alert">
            Use up to 16 lines and 4,096 UTF-8 bytes, without control
            characters.
          </small>
        )}
        {emoji.menu}
        <div className="pair-entry">
          <textarea
            ref={field}
            rows={Math.min(4, draft.split("\n", 4).length)}
            aria-autocomplete="list"
            aria-controls={emoji.controls}
            aria-activedescendant={emoji.selected}
            aria-describedby="draft-help"
            autoComplete="off"
            spellCheck={false}
            onClick={emoji.close}
            onBlur={emoji.close}
            aria-label="Message #general"
            placeholder="Message #general"
            value={draft}
            maxLength={4097}
            onChange={(e) => {
              if (!emoji.change(e))
                edit(e.target.value.replace(/\r\n?/g, "\n"));
            }}
            onKeyDown={(e) => {
              if (
                e.nativeEvent.isComposing ||
                e.keyCode === 229 ||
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
            aria-label="Send"
            disabled={!ready}
            onClick={() => void submit()}
          >
            <Send />
          </button>
        </div>
        <small id="draft-help">
          Enter sends · Shift+Enter adds a line · Type :wave: for 👋
        </small>
      </div>
      <dialog
        ref={dialog}
        aria-labelledby="pair-confirm"
        onCancel={() => setConfirm(null)}
      >
        <h2 id="pair-confirm">
          {confirm === "revoke" ? "Revoke guest?" : "Leave this room?"}
        </h2>
        <p>
          Your session ends and unsent messages are lost. The other person’s
          copy is not erased.
        </p>
        <div className="pair-buttons">
          <button onClick={() => setConfirm(null)}>Cancel</button>
          <button
            disabled={busy}
            onClick={() => {
              if (confirm) void act({ type: confirm });
              setConfirm(null);
            }}
          >
            {confirm === "revoke" ? "Revoke guest" : "Leave room"}
          </button>
        </div>
      </dialog>
    </main>
  );
}

export function Paired() {
  const [state, set] = useState<Pair | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, warn] = useState("");
  const [unavailable, offline] = useState(false);
  const hideInvite = () =>
    set((prev) => (prev?.code ? { ...prev, code: null } : prev));
  const pending = useRef(false),
    version = useRef(0);
  const act: Act = async (action) => {
    if (pending.current) return false;
    pending.current = true;
    version.current++;
    if (action.type === "leave") hideInvite();
    setBusy(true);
    warn("");
    try {
      const next = await request(action);
      offline(false);
      set(next);
      return next.phase === "open";
    } catch {
      warn("Action refused. Check the room and try again.");
      return false;
    } finally {
      pending.current = false;
      setBusy(false);
    }
  };
  useEffect(() => {
    document.title = relayed ? "Pigeon · Relay pair" : "Pigeon · Local pair";
    let stop = false;
    let timer: number, watchdog: number;
    async function refresh() {
      const seq = version.current;
      if (!pending.current) {
        // A stalled poll must not leave a revealed invitation on screen.
        // Keep only one outstanding request, even if IPC never recovers.
        const stale = () => {
          if (!stop) {
            offline(true);
            hideInvite();
          }
        };
        watchdog = window.setTimeout(stale, 5000);
        try {
          const next = await request({ type: "status" });
          if (!stop && seq === version.current) {
            offline(false);
            set((prev) => {
              const retained =
                prev?.phase === "hosting" &&
                next.phase === "hosting" &&
                next.pin === prev.pin
                  ? prev.code
                  : null;
              if (
                prev &&
                prev.phase === next.phase &&
                prev.pin === next.pin &&
                prev.code === retained &&
                prev.owner === next.owner &&
                prev.pending === next.pending &&
                prev.sending === next.sending &&
                prev.expires === next.expires &&
                prev.messages.length === next.messages.length &&
                prev.messages.every(
                  (m, i) =>
                    m.body === next.messages[i].body &&
                    m.mine === next.messages[i].mine &&
                    m.delivered === next.messages[i].delivered,
                )
              )
                return prev;
              return { ...next, code: retained };
            });
          }
        } catch {
          stale();
        } finally {
          clearTimeout(watchdog);
        }
      }
      if (!stop) timer = window.setTimeout(refresh, 450);
    }
    void refresh();
    return () => {
      stop = true;
      clearTimeout(timer);
      clearTimeout(watchdog);
    };
  }, []);
  return (
    <div className="app paired">
      {error && (
        <div role="alert">
          {error}
          <button onClick={() => warn("")}>Dismiss</button>
        </div>
      )}
      {unavailable && (
        <div role="alert">Room status unavailable. Checking again…</div>
      )}
      {state ? (
        state.phase === "open" ? (
          <Room state={state} act={act} busy={busy || unavailable} />
        ) : (
          <Welcome
            key={state.phase}
            state={state}
            act={act}
            busy={busy || unavailable}
          />
        )
      ) : (
        !error && !unavailable && <p role="status">Checking room…</p>
      )}
    </div>
  );
}
