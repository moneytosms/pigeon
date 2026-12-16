import { useEffect, useLayoutEffect, useRef, useState } from "react";
import type { Address, HostedState } from "./hosted.ts";
import { bodyOk } from "./message.ts";
import { Checkbox } from "./ui/components.tsx";

type Grant = {
  token: string;
  roomId: string;
  ownerId: string;
  peers: Set<string>;
  armedAt: number;
  expiresAt: number;
  abort: AbortController;
  seen: Set<string>;
};

async function post(
  path: "arm" | "disarm" | "background",
  token: string,
  data: object,
  signal?: AbortSignal,
) {
  return fetch("/api/pigeon/" + path, {
    method: "POST",
    credentials: "omit",
    redirect: "error",
    cache: "no-store",
    mode: "same-origin",
    referrerPolicy: "no-referrer",
    signal,
    headers: {
      "Content-Type": "application/json",
      "X-Pigeon-Capability": token,
    },
    body: JSON.stringify(data),
  });
}

export function BackgroundPigeon({
  state,
  paused,
  send,
}: {
  state: Pick<
    HostedState,
    "roomId" | "selfId" | "members" | "phase" | "sending" | "humanOnly"
  > & { messages: Omit<HostedState["messages"][number], "sender">[] };
  paused: boolean;
  send: (body: string, address?: Address) => Promise<boolean>;
}) {
  const [token, setToken] = useState("");
  const [selected, setSelected] = useState<string[]>([]);
  const [clarify, setClarify] = useState(false);
  const [armed, showArmed] = useState(false);
  const [busy, setBusy] = useState(false);
  const [notice, say] = useState("");
  const active = useRef<Grant | null>(null);
  const arming = useRef<AbortController | null>(null);
  const working = useRef(false);
  const current = useRef({ state, send, paused });
  current.current = { state, send, paused };
  const roomId = state.roomId;
  const ownerId = state.selfId;
  const peers = state.members?.filter((m) => m.id !== ownerId) ?? [];
  const eligible =
    selected.length > 0 &&
    selected.every((id) => peers.some((m) => m.id === id));

  function stop(silent = false) {
    arming.current?.abort();
    arming.current = null;
    const grant = active.current;
    active.current = null;
    if (grant) {
      grant.abort.abort();
      void post("disarm", grant.token, {}).catch(() => {});
    }
    if (!silent) {
      setToken("");
      showArmed(false);
      setBusy(false);
    }
  }

  useLayoutEffect(() => {
    if (paused || state.phase !== "open") stop();
  }, [paused, state.phase]);
  useLayoutEffect(() => () => stop(true), [roomId, ownerId]);

  async function arm() {
    if (
      !roomId ||
      !ownerId ||
      !eligible ||
      paused ||
      state.phase !== "open" ||
      !/^[\w-]{43}$/.test(token) ||
      arming.current ||
      active.current
    )
      return;
    const control = new AbortController();
    arming.current = control;
    const start = Date.now();
    const timeout = setTimeout(() => control.abort(), 5000);
    const chosen = [...selected];
    const cap = token;
    setBusy(true);
    setToken("");
    try {
      const res = await post(
        "arm",
        cap,
        { roomId, ownerId, memberIds: chosen, approved: true, clarify },
        control.signal,
      );
      if (!res.ok) throw Error();
      const { expiresAt } = await res.json();
      if (
        arming.current !== control ||
        control.signal.aborted ||
        current.current.paused ||
        current.current.state.roomId !== roomId ||
        current.current.state.phase !== "open" ||
        !Number.isSafeInteger(expiresAt) ||
        expiresAt <= Date.now() ||
        expiresAt > start + 61 * 60_000
      )
        throw Error();
      active.current = {
        token: cap,
        roomId,
        ownerId,
        peers: new Set(chosen),
        armedAt: Date.now(),
        expiresAt,
        abort: new AbortController(),
        seen: new Set(),
      };
      showArmed(true);
      say(
        "Armed for observed session status only. Other questions still need review.",
      );
    } catch {
      if (arming.current === control) {
        say(
          "Could not arm status replies. Check the local companion and activation code.",
        );
        if (control.signal.aborted)
          void post("disarm", cap, {}).catch(() => {});
      }
    } finally {
      clearTimeout(timeout);
      if (arming.current === control) {
        arming.current = null;
        setBusy(false);
      }
    }
  }

  useEffect(() => {
    if (!armed) return;
    const grant = active.current;
    if (!grant) return;
    const timer = setTimeout(
      () => {
        stop();
        say("Background status approval expired.");
      },
      Math.max(0, grant.expiresAt - Date.now()),
    );
    return () => clearTimeout(timer);
  }, [armed]);

  useEffect(() => {
    const grant = active.current;
    if (
      !grant ||
      !armed ||
      working.current ||
      paused ||
      state.phase !== "open" ||
      state.sending ||
      state.roomId !== grant.roomId ||
      state.selfId !== grant.ownerId ||
      Date.now() >= grant.expiresAt
    )
      return;
    const members = new Set(peers.map((p) => p.id));
    const isAnswered = state.messages
      .filter((m) => m.origin === "pigeon")
      .map((m) => m.replyTo);
    const next = state.messages.find(
      (m) =>
        m.id &&
        !m.mine &&
        m.authorId &&
        m.createdAt &&
        m.origin === "human" &&
        m.targetId === grant.ownerId &&
        m.createdAt >= grant.armedAt &&
        members.has(m.authorId) &&
        grant.peers.has(m.authorId) &&
        !grant.seen.has(m.id) &&
        !isAnswered.includes(m.id),
    );
    if (!next?.id) return;
    const id = next.id;
    if (grant.seen.size >= 256) {
      stop();
      say("Background status reached its room limit.");
      return;
    }
    grant.seen.add(id);
    working.current = true;
    void (async () => {
      try {
        const res = await post(
          "background",
          grant.token,
          {
            roomId: grant.roomId,
            authorId: next.authorId,
            targetId: next.targetId,
            id,
            createdAt: next.createdAt,
            origin: next.origin,
            text: next.body,
          },
          grant.abort.signal,
        );
        if (!res.ok) return;
        const { text } = await res.json();
        const latest = current.current;
        if (
          !bodyOk(text) ||
          active.current !== grant ||
          grant.abort.signal.aborted ||
          latest.paused ||
          latest.state.phase !== "open" ||
          latest.state.roomId !== grant.roomId ||
          !latest.state.members?.some((m) => m.id === next.authorId) ||
          Date.now() >= grant.expiresAt
        )
          return;
        await latest.send(text, { origin: "pigeon", replyTo: id });
      } catch {
        // Refusals or closed rooms must not send or silently widen the grant.
      } finally {
        working.current = false;
      }
    })();
  }, [armed, state, paused]);

  if (!roomId || !ownerId || paused || state.humanOnly !== false) return null;
  return (
    <details className="live-tools pair-intro" open={armed || undefined}>
      <summary>Background session status</summary>
      {armed ? (
        <button
          onClick={() => {
            stop();
            say("Background status paused.");
          }}
        >
          Pause background status
        </button>
      ) : (
        <>
          <small>
            Choose who may ask for the status of your one scoped local
            workspace. No model or transcript is used for these automatic
            replies.
          </small>
          {peers.map((peer) => (
            <Checkbox
              key={peer.id}
              label={`${peer.name} · ${peer.id.slice(0, 8)}`}
              checked={selected.includes(peer.id)}
              onChange={(e) =>
                setSelected((ids) =>
                  e.target.checked
                    ? [...ids, peer.id]
                    : ids.filter((id) => id !== peer.id),
                )
              }
            />
          ))}
          <Checkbox
            label="Allow one follow-up question if status is unknown"
            checked={clarify}
            disabled={busy}
            onChange={(e) => setClarify(e.target.checked)}
          />
          <input
            aria-label="Background activation code"
            type="password"
            autoComplete="off"
            spellCheck={false}
            value={token}
            maxLength={43}
            onChange={(e) => setToken(e.target.value)}
          />
          <button
            disabled={!eligible || busy || !/^[\w-]{43}$/.test(token)}
            onClick={() => void arm()}
          >
            Enable background status
          </button>
        </>
      )}
      {notice && <small role="status">{notice}</small>}
    </details>
  );
}
