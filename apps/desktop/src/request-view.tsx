import { useEffect, useState } from "react";
import { Bird, Check, CirclePause, X } from "lucide-react";
import {
  time,
  type API,
  type Inbox,
  type Room,
  type Settings,
  type Autonomy,
} from "./view-api.ts";
import { readiness, useProviders } from "./agent-view.tsx";
import { plainError } from "./capabilities.ts";
export function RequestReview({
  row,
  room,
  api,
  done,
}: {
  row: Inbox;
  room: Room;
  api: API;
  done: () => void;
}) {
  const [text, edit] = useState(row.answer ?? "");
  const [busy, set] = useState(false);
  const [failed, warn] = useState(false);
  const name =
    room.members.find((m) => m.id === row.asker)?.name ??
    row.asker.slice(0, 10);
  async function decide(decision: "approve" | "prepare" | "decline") {
    set(true);
    warn(false);
    try {
      await api({
        op: "ask_review",
        request_id: row.request_id,
        decision,
        ...(decision === "approve" ? { text } : {}),
      });
      done();
    } catch {
      warn(true);
    } finally {
      set(false);
    }
  }
  return (
    <section className="review">
      <div className="row">
        <Bird />
        <strong>{name} asked your pigeon</strong>
        <small>{time(row.at)}</small>
      </div>
      <p dir="auto">{row.question}</p>
      {row.held ? (
        <small>Not sent on its own: {row.held}.</small>
      ) : (
        row.needs_owner && (
          <small>Your pigeon handed this back for you to check first.</small>
        )
      )}
      {row.status === "checking" ? (
        <>
          <small>
            Preparing a draft shares the question and selected project context
            with your provider.
          </small>
          <div className="row">
            <button disabled={busy} onClick={() => decide("decline")}>
              Decline
            </button>
            <button
              disabled={busy}
              className="primary"
              onClick={() => decide("prepare")}
            >
              Prepare draft
            </button>
          </div>
        </>
      ) : row.status === "review" ? (
        <>
          <label>
            Private draft
            <textarea
              rows={3}
              value={text}
              onChange={(e) => edit(e.target.value)}
            />
          </label>
          <div className="row">
            <button disabled={busy} onClick={() => decide("decline")}>
              <X />
              Decline
            </button>
            <button
              disabled={busy || !text.trim()}
              className="primary"
              onClick={() => decide("approve")}
            >
              <Check />
              Approve and send
            </button>
          </div>
        </>
      ) : row.status === "running" ? (
        <div className="row">
          <small role="status">Preparing a private draft…</small>
          <button disabled={busy} onClick={() => decide("decline")}>
            <X />
            Cancel draft
          </button>
        </div>
      ) : (
        <small>
          {row.status === "failed" ? "Couldn’t prepare a draft." : "Checking…"}
        </small>
      )}
      {failed && (
        <p role="alert">
          Couldn’t update this request. Check its status before retrying.
        </p>
      )}
    </section>
  );
}

export function MyPigeon({ api, room }: { api: API; room: Room }) {
  const { all, problem } = useProviders(api);
  const [state, set] = useState<Settings>();
  const [provider, choose] = useState("");
  const [project, pick] = useState("");
  const [sent, log] = useState<Inbox[]>([]);
  const [busy, loading] = useState(false);
  const [error, warn] = useState("");
  const [rev, recheck] = useState(0);
  const [auto, setAuto] = useState<Autonomy>();
  useEffect(() => {
    let alive = true;
    api<Autonomy>({ op: "autonomy_get", room: room.id }).then(
      (r) => {
        if (alive) setAuto(r);
      },
      () => {
        if (alive) setAuto(undefined);
      },
    );
    api<Settings>({ op: "ask_settings", room: room.id }).then(
      (r) => {
        if (alive) {
          set(r);
          choose(r.provider ?? "");
          pick(r.project ?? "");
        }
      },
      () => {
        if (alive) warn("Couldn’t load permissions.");
      },
    );
    api<Inbox[]>({ op: "ask_log", room: room.id }).then(
      (rows) => {
        if (alive) log(rows.filter((r) => r.room === room.id && r.automatic));
      },
      () => {
        if (alive) warn("Couldn’t read the sent log.");
      },
    );
    return () => {
      alive = false;
    };
  }, [api, room.id, rev]);
  async function save(update: Parameters<API>[0]) {
    loading(true);
    warn("");
    try {
      await api(update);
      recheck((n) => n + 1);
    } catch (e) {
      warn(plainError(e));
    } finally {
      loading(false);
    }
  }
  const active = all?.find((p) => p.id === provider);
  const mine = auto?.rooms.find((r) => r.room === room.id);
  const unchanged =
    state?.configured &&
    state.provider === provider &&
    project === state.project;
  return (
    <div className="settings">
      <small>Private to you · {room.name}</small>
      {problem && <p role="alert">Provider status is unavailable.</p>}
      <label>
        Provider
        <select value={provider} onChange={(e) => choose(e.target.value)}>
          <option value="">Choose a provider</option>
          {all?.map((p) => (
            <option
              key={p.id}
              value={p.id}
              disabled={!p.installed || p.signed_in === false}
            >
              {p.id} · {readiness(p)}
            </option>
          ))}
        </select>
      </label>
      <label>
        Project directory
        <input
          value={project}
          onChange={(e) => pick(e.target.value)}
          placeholder="/absolute/path/to/project"
        />
      </label>
      <p>
        Questions and relevant project material can go to your provider. You
        review replies before sharing unless you turn on more below.
      </p>
      <button
        className="primary"
        disabled={
          busy ||
          !state ||
          !active?.installed ||
          active.signed_in === false ||
          !project.trim() ||
          unchanged
        }
        onClick={() =>
          save({
            op: "ask_binding",
            room: room.id,
            provider,
            project: project.trim(),
          })
        }
      >
        Save for this room
      </button>
      {state && (
        <button
          disabled={busy}
          onClick={() => save({ op: "ask_pause", paused: !state.paused })}
        >
          <CirclePause />
          {state.paused ? "Resume auto-replies" : "Pause all auto-replies"}
        </button>
      )}
      {unchanged && active && mine && (
        <>
          <h3>When teammates ask</h3>
          <label>
            Your pigeon
            <select
              value={mine.level}
              disabled={busy}
              onChange={(e) =>
                save({
                  op: "autonomy_set",
                  room: room.id,
                  level: e.target.value,
                })
              }
            >
              <option value="ask">Asks you before it starts</option>
              <option value="draft">Drafts on its own, you send</option>
              <option value="auto">Drafts and sends when allowed</option>
            </select>
          </label>
          {mine.stepped_down && (
            <p role="status">
              Switched back to drafts after three replies in a row were held for
              you.
            </p>
          )}
          {mine.level !== "ask" && !mine.provider_cleared && (
            <label className="tick">
              <input
                type="checkbox"
                checked={false}
                disabled={busy || active.signed_in !== true}
                onChange={() => {
                  if (
                    window.confirm(
                      `Let ${active.id} answer teammates' questions with nobody watching? Questions and project material go to it without you seeing them first. This stops when ${active.id} updates or signs out.`,
                    )
                  )
                    save({
                      op: "autonomy_provider",
                      provider: active.id,
                      enabled: true,
                      accept: true,
                    });
                }}
              />
              Let {active.id} run with nobody watching
            </label>
          )}
          {mine.provider_cleared && (
            <label className="tick">
              <input
                type="checkbox"
                checked
                disabled={busy}
                onChange={() =>
                  save({
                    op: "autonomy_provider",
                    provider: active.id,
                    enabled: false,
                  })
                }
              />
              {active.id} can run with nobody watching
            </label>
          )}
          {mine.level === "auto" && auto && (
            <small>
              Sent on their own in the last hour: {auto.sent_last_hour} of{" "}
              {auto.cap_per_hour}. Replies with links, paths, code or
              credential-like text always wait for you.
            </small>
          )}
        </>
      )}
      {unchanged && active && (
        <>
          <h3>Trusted teammates</h3>
          {active.signed_in !== true ? (
            <p>Sign in to this provider to trust teammates.</p>
          ) : (
            room.members
              .filter((p) => !p.mine)
              .map((p) => (
                <label key={p.id} className="tick">
                  <input
                    type="checkbox"
                    checked={state.trusted.includes(p.id)}
                    disabled={busy}
                    onChange={(e) =>
                      save({
                        op: "ask_trust",
                        room: room.id,
                        member: p.id,
                        enabled: e.target.checked,
                      })
                    }
                  />
                  {p.name} · {p.id.slice(0, 8)}
                </label>
              ))
          )}
        </>
      )}
      <h3>Auto-sent in this room</h3>
      {sent.length ? (
        sent.map((r) => (
          <section key={r.request_id} className="review">
            <small>
              {room.members.find((m) => m.id === r.asker)?.name ??
                r.asker.slice(0, 10)}{" "}
              · {time(r.at, true)}
            </small>
            <p>{r.question}</p>
            <p className="answer">{r.answer}</p>
          </section>
        ))
      ) : (
        <small>No automatic replies yet.</small>
      )}
      {error && <p role="alert">{error}</p>}
    </div>
  );
}
