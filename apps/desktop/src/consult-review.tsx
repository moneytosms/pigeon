import { useEffect, useRef, useState } from "react";
import { ChevronDown } from "lucide-react";
import { SnapshotInbox } from "./consult.ts";

// Private, local rule. No room object, provider, process or chat callback.
function Review({ inbox, reset }: { inbox: SnapshotInbox; reset: () => void }) {
  const [view, setView] = useState(() => inbox.view());
  const [now, tick] = useState(Date.now);
  const decision = useRef<HTMLDivElement>(null);
  const visible = view.phase === "pending" || view.phase === "running" || view.phase === "ready";
  useEffect(() => {
    if (!visible) return;
    const refresh = () => {
      tick(Date.now());
      setView(inbox.view());
    };
    const timer = setInterval(refresh, 250);
    document.addEventListener("visibilitychange", refresh);
    return () => {
      clearInterval(timer);
      document.removeEventListener("visibilitychange", refresh);
    };
  }, [visible, inbox]);
  useEffect(() => () => { inbox.cancel(); }, [inbox]);

  function update() {
    setView(inbox.view());
    decision.current?.focus();
  }
  function approve() {
    if (inbox.view().phase !== "pending") return update();
    void inbox.approve().catch(() => inbox.cancel());
    update();
  }
  const seconds = Math.max(0, Math.ceil((view.expiresAt - now) / 1000));
  return (
    <div className="consult-review" aria-label="Private request" role="group">
      {visible && <>
        <small>Private to this window</small>
        <p><strong>{view.question}</strong></p>
        <div className="consult-source">
          <small>{view.source} · <time dateTime={new Date(view.observedAt).toISOString()}>
            {new Date(view.observedAt).toLocaleTimeString()}
          </time></small>
          {view.summary}
        </div>
        <p>Check these counts once. No live session, provider call or room post.</p>
      </>}
      <div ref={decision} tabIndex={-1} role="status" aria-atomic="true">
        {view.phase === "running" && "Checking locally…"}
        {view.phase === "ready" && <><strong>Private result</strong><p>{view.answer}</p></>}
        {view.phase === "declined" && "Request declined."}
        {view.phase === "cancelled" && "Review cancelled."}
        {view.phase === "expired" && "Request expired."}
        {view.phase === "unavailable" && "Review unavailable. Try again later."}
      </div>
      {visible && <small>Expires in {seconds}s</small>}
      <div className="consult-actions">
        {view.phase === "pending" ? (
          <>
            <button type="button" className="primary" onClick={approve}>Approve once</button>
            <button type="button" onClick={() => { inbox.decline(); update(); }}>Decline</button>
          </>
        ) : view.phase === "running" ? (
          <button type="button" onClick={() => { inbox.cancel(); update(); }}>Cancel review</button>
        ) : <button type="button" onClick={reset}>New review</button>}
      </div>
    </div>
  );
}

const fields = ["Passed", "Failed", "Pending"] as const;
function SelectCounts() {
  const [inbox, setInbox] = useState<SnapshotInbox | null>(null);
  const [manual, enter] = useState(false);
  const [invalid, warn] = useState(false);
  function reset() {
    setInbox(null);
    enter(false);
    warn(false);
  }
  if (inbox) return <Review inbox={inbox} reset={reset} />;
  return (
    <div>
      <p>A local rule checks a single test run. Enter totals only, never logs or credentials.</p>
      {!manual ? (
        <div className="consult-actions">
          <button type="button" onClick={() => enter(true)}>Enter counts</button>
          <button type="button" onClick={() => setInbox(new SnapshotInbox())}>Use example</button>
        </div>
      ) : (
        <form autoComplete="off" onSubmit={e => {
          e.preventDefault();
          const form = new FormData(e.currentTarget);
          const values = fields.map(name => String(form.get(name)));
          if (values.some(s => !/^[0-9]{1,5}$/.test(s))) return warn(true);
          const [passed, failed, pending] = values.map(Number);
          try {
            setInbox(SnapshotInbox.manual({ passed, failed, pending }));
          } catch {
            warn(true);
          }
        }}>
          <div className="consult-fields">
            {fields.map(name => (
              <label key={name}>{name}
                <input name={name} inputMode="numeric" required pattern="[0-9]{1,5}"
                  autoComplete="off" maxLength={5} onChange={() => warn(false)} />
              </label>
            ))}
          </div>
          {invalid && <small role="alert">Enter whole counts totaling at most 10,000.</small>}
          <div className="consult-actions">
            <button type="submit">Review counts</button>
            <button type="button" onClick={reset}>Back</button>
          </div>
        </form>
      )}
    </div>
  );
}

export function ConsultReview() {
  const [expanded, setExpanded] = useState(false);
  return (
    <div>
      <button type="button" className="consult-trigger" aria-expanded={expanded}
        aria-controls="consult-panel" onClick={() => setExpanded(!expanded)}>
        <ChevronDown aria-hidden /> Try a private review
      </button>
      <div id="consult-panel" hidden={!expanded}>{expanded && <SelectCounts />}</div>
    </div>
  );
}
