import { useEffect, useRef, useState } from "react";
import type { RoomPigeonProfile } from "./pigeon-room-profile.tsx";
import { bodyOk } from "./message.ts";

declare const __PIGEON_COMPANION__: boolean;
export const companion =
  typeof __PIGEON_COMPANION__ !== "undefined" && __PIGEON_COMPANION__;

export function PigeonRequest({
  activation,
  roomProfile,
  remember,
  question,
  deadline,
  disabled,
  reply,
}: {
  activation: string;
  roomProfile: RoomPigeonProfile;
  remember: (code: string) => void;
  question: string;
  deadline: number;
  disabled: boolean;
  reply: (body: string) => Promise<boolean>;
}) {
  const [code, setCode] = useState("");
  const [draft, setDraft] = useState<string | null>(null);
  const [notice, setNotice] = useState("");
  const [closed, close] = useState("");
  const [busy, work] = useState(false);
  const controller = useRef<AbortController | null>(null);
  const [reuse, allowReuse] = useState(false);
  const [includeCounts, consent] = useState(false);
  const [includeSessions, authorizeSessions] = useState(false);
  const [counts, update] = useState({ passed: "", failed: "", skipped: "" });
  const credential = activation || code;
  const eligible =
    /^[\w-]{43}$/.test(credential) &&
    (!includeCounts ||
      Object.values(counts).every((value) => /^\d{1,6}$/.test(value)));
  useEffect(() => {
    if (activation) setCode("");
  }, [activation]);
  function stop(reason: string) {
    controller.current?.abort();
    controller.current = null;
    setCode("");
    setDraft(null);
    close(reason);
  }
  useEffect(() => {
    const timer = setTimeout(
      () => stop("Request expired"),
      Math.max(0, deadline - Date.now()),
    );
    return () => {
      clearTimeout(timer);
      controller.current?.abort();
      controller.current = null;
    };
  }, [deadline]);

  async function prepare() {
    if (
      !companion ||
      !eligible ||
      busy ||
      disabled ||
      controller.current ||
      Date.now() >= deadline
    )
      return;
    const task = new AbortController();
    controller.current = task;
    setNotice("");
    work(true);
    setCode("");
    const timer = setTimeout(() => task.abort(), 90000);
    try {
      const res = await fetch("/api/pigeon/draft", {
        method: "POST",
        redirect: "error",
        credentials: "omit",
        cache: "no-store",
        mode: "same-origin",
        referrerPolicy: "same-origin",
        headers: {
          "Content-Type": "application/json",
          "X-Pigeon-Capability": credential,
        },
        body: JSON.stringify({
          question,
          approved: true,
          ...(Object.keys(roomProfile).length ? { roomProfile } : {}),
          ...(includeSessions ? { sessionApproved: true } : {}),
          ...(includeCounts
            ? {
                evidenceApproved: true,
                evidence: {
                  passed: Number(counts.passed),
                  failed: Number(counts.failed),
                  skipped: Number(counts.skipped),
                },
              }
            : {}),
        }),
        signal: task.signal,
      });
      if (!res.ok) throw Error();
      const data = await res.json();
      if (typeof data?.draft !== "string" || !bodyOk(data.draft)) throw Error();
      if (
        controller.current === task &&
        !task.signal.aborted &&
        Date.now() < deadline
      ) {
        if (reuse && !activation) remember(credential);
        setDraft(data.draft);
      }
    } catch {
      if (controller.current === task) {
        if (activation) remember("");
        setNotice(
          "No draft received. Check the companion, activation code and provider. Nothing was posted.",
        );
      }
    } finally {
      clearTimeout(timer);
      if (controller.current === task) {
        controller.current = null;
        work(false);
      }
    }
  }
  async function publish() {
    if (
      !companion ||
      !draft ||
      !bodyOk(draft) ||
      disabled ||
      busy ||
      Date.now() >= deadline
    )
      return;
    work(true);
    if (await reply(draft)) stop("Reply sent");
    work(false);
  }
  if (closed) return <small>{closed}</small>;
  return (
    <section className="pigeon-request" aria-label="Request for your pigeon">
      <b>Your pigeon was asked</b>
      {!companion ? (
        <p>
          Agent offline. Join from the local Pigeon companion to prepare
          replies. This tab cannot access your agent.
        </p>
      ) : draft === null ? (
        <>
          <p>
            Your provider receives the question and any test totals you choose.
            Review the draft before sharing with everyone.
          </p>
          {activation ? (
            <p>Companion active · Pause to forget the code</p>
          ) : (
            <>
              <input
                type="password"
                aria-label="Activation code"
                placeholder="Activation code from your terminal"
                autoComplete="off"
                spellCheck={false}
                value={code}
                maxLength={43}
                disabled={busy}
                onChange={(e) => setCode(e.target.value)}
              />
              <label className="pigeon-switch">
                <input
                  type="checkbox"
                  checked={reuse}
                  disabled={busy}
                  onChange={(e) => allowReuse(e.target.checked)}
                />
                Remember activation for this room
              </label>
            </>
          )}
          <label className="pigeon-switch">
            <input
              type="checkbox"
              disabled={busy}
              checked={includeCounts}
              onChange={(e) => consent(e.target.checked)}
            />
            Include my test counts for this question
          </label>
          {includeCounts && (
            <div className="pigeon-counts">
              {(["passed", "failed", "skipped"] as const).map((field) => (
                <label key={field}>
                  {field}
                  <input
                    inputMode="numeric"
                    autoComplete="off"
                    disabled={busy}
                    value={counts[field]}
                    onChange={(e) =>
                      update({ ...counts, [field]: e.target.value })
                    }
                  />
                </label>
              ))}
              <small>
                Enter 0 to 999999 for each count. No files or logs are shared.
              </small>
            </div>
          )}
          <label className="pigeon-switch">
            <input type="checkbox" checked={includeSessions} disabled={busy}
              onChange={e => authorizeSessions(e.target.checked)} /> Allow this draft to read scoped session status
          </label>
          {notice && <p role="alert">{notice}</p>}
          <button
            className="primary"
            disabled={!eligible || busy || disabled}
            onClick={prepare}
          >
            {busy ? "Preparing…" : "Prepare draft"}
          </button>
        </>
      ) : (
        <>
          <p>
            Private draft · Review for sensitive details before sending to the
            room.
          </p>
          <textarea
            aria-label="Pigeon draft"
            rows={4}
            value={draft}
            spellCheck={false}
            disabled={busy}
            onChange={(e) => setDraft(e.target.value)}
          />
          {!bodyOk(draft) && (
            <p role="alert">Use up to 16 lines and 4,096 UTF-8 bytes.</p>
          )}
          <button
            className="primary"
            disabled={!bodyOk(draft) || disabled || busy}
            onClick={publish}
          >
            Send reply
          </button>
        </>
      )}
      <button
        disabled={busy && draft !== null}
        onClick={() => stop("Declined locally")}
      >
        Decline request
      </button>
    </section>
  );
}
