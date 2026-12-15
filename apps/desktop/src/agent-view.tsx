import { useEffect, useState } from "react";
import { Bird, Check, CirclePause, Clock3, LockKeyhole, X } from "lucide-react";
import {
  time,
  type API,
  type Inbox,
  type Provider,
  type Room,
  type Session,
  type Settings,
  type Autonomy,
} from "./view-api.ts";

export function useProviders(api: API) {
  const [all, set] = useState<Provider[]>();
  const [problem, failed] = useState(false);
  const [counter, tick] = useState(0);
  useEffect(() => {
    let alive = true;
    failed(false);
    api<Provider[]>({ op: "providers" }).then(
      (p) => {
        if (alive) set(p);
      },
      () => {
        if (alive) failed(true);
      },
    );
    return () => {
      alive = false;
    };
  }, [api, counter]);
  return { all, problem, refresh: () => tick((n) => n + 1) };
}

function readiness(p: Provider) {
  if (!p.installed) return "Not installed";
  if (p.signed_in === false) return "Sign in required";
  if (p.signed_in == null) return "Sign-in not verified";
  return p.approval_only ? "Review required" : "Ready";
}

export function Agents({ api }: { api: API }) {
  const { all, problem, refresh } = useProviders(api);
  const [selected, choose] = useState("");
  const provider =
    all?.find((p) => p.id === selected) ??
    all?.find((p) => p.installed) ??
    all?.[0];
  return (
    <section className="owner-panel">
      <div className="row">
        <LockKeyhole />
        Only you can see this
      </div>
      <div className="row spread">
        <h2>Your agents</h2>
        <button onClick={refresh}>Refresh</button>
      </div>
      {problem ? (
        <p role="alert">
          Couldn’t read local provider status. Check Pigeon and refresh.
        </p>
      ) : !all ? (
        <p>Checking installed providers…</p>
      ) : !all.length ? (
        <p>No providers found.</p>
      ) : (
        <div className="providers">
          {all.map((p) => (
            <button
              key={p.id}
              aria-pressed={p.id === provider?.id}
              onClick={() => choose(p.id)}
            >
              <strong>{p.id}</strong>
              <small>{readiness(p)}</small>
              {p.version && <small>{p.version}</small>}
            </button>
          ))}
        </div>
      )}
      {provider && (
        <ProjectInspector key={provider.id} api={api} provider={provider} />
      )}
    </section>
  );
}

function ProjectInspector({ api, provider }: { api: API; provider: Provider }) {
  const [project, pick] = useState("");
  const [scope, useScope] = useState("");
  const [sessions, list] = useState<Session[]>();
  const [session, select] = useState<Session>();
  const [question, type] = useState("");
  const [result, answer] = useState("");
  const [request, setRequest] = useState("");
  const [error, warn] = useState("");
  const [revision, reload] = useState(0);
  const enabled = provider.installed && provider.signed_in !== false;
  useEffect(() => {
    let alive = true;
    list(undefined);
    select(undefined);
    type("");
    answer("");
    warn("");
    if (enabled)
      api<Session[]>({
        op: "sessions",
        provider: provider.id,
        ...(scope ? { project: scope } : {}),
      }).then(
        (s) => {
          if (alive) list(s);
        },
        () => {
          if (alive) list([]);
        },
      );
    return () => {
      alive = false;
    };
  }, [api, provider.id, scope, enabled, revision]);
  useEffect(() => {
    if (!request) return;
    let alive = true;
    const op = session ? "query" : "ask";
    api<{ answer: string }>({
      op,
      provider: provider.id,
      project: session?.project ?? scope,
      ...(session ? { session_id: session.id } : {}),
      request_id: request,
      question,
    })
      .then(
        (r) => {
          if (alive) answer(r.answer);
        },
        () => {
          if (alive)
            warn(
              "No answer. Check the provider login and project access, then try again.",
            );
        },
      )
      .finally(() => {
        if (alive) {
          alive = false;
          setRequest("");
        }
      });
    return () => {
      if (alive) {
        alive = false;
        void api({ op: "cancel", request_id: request }).catch(() => {});
      }
    };
  }, [request, api, session, scope, question, provider.id]);
  if (!enabled)
    return (
      <p>{provider.sign_in || "Open the provider’s own app to check setup."}</p>
    );
  const groups = new Map<string, Session[]>();
  for (const row of sessions ?? []) {
    if (!groups.has(row.project)) groups.set(row.project, []);
    groups.get(row.project)!.push(row);
  }
  return (
    <div className="inspector">
      <h3>Projects and sessions</h3>
      <form
        className="browse"
        onSubmit={(e) => {
          e.preventDefault();
          if (!request) {
            useScope(project.trim());
            reload((n) => n + 1);
          }
        }}
      >
        <input
          aria-label="Project directory"
          placeholder="Absolute project directory"
          disabled={!!request}
          value={project}
          onChange={(e) => pick(e.target.value)}
        />
        <button disabled={!!request}>Show sessions</button>
      </form>
      {!sessions ? (
        <p>Looking for sessions…</p>
      ) : !sessions.length ? (
        <p>
          {scope
            ? "No sessions available for this directory."
            : "Choose a project directory to see recent sessions."}
        </p>
      ) : (
        [...groups].map(([dir, entries]) => (
          <div key={dir} className="group">
            <strong>{dir}</strong>
            {entries.map((s) => (
              <button
                key={s.id}
                aria-pressed={s.id === session?.id}
                disabled={!!request}
                onClick={() => {
                  select(session?.id === s.id ? undefined : s);
                  type("");
                  answer("");
                  warn("");
                }}
              >
                <Clock3 />
                {s.state === "running" ? "Running" : "Recent"} ·{" "}
                {time(s.at, true)}
                <small>{s.id.slice(0, 10)}</small>
              </button>
            ))}
          </div>
        ))
      )}
      {(scope || session) && (
        <div className="solo">
          <label>
            {session
              ? "Ask about session " + session.id.slice(0, 10)
              : "Ask about " + scope}
            <textarea
              value={question}
              disabled={!!request}
              onChange={(e) => type(e.target.value)}
              rows={3}
              placeholder="What changed?"
            />
          </label>
          <small>Sent to {provider.id}, never to your room.</small>
          {request ? (
            <button
              onClick={() => {
                setRequest("");
                warn("Cancelled.");
              }}
            >
              Cancel
            </button>
          ) : (
            <button
              className="primary"
              disabled={
                !question.trim() || (!!scope && project.trim() !== scope)
              }
              onClick={() => {
                answer("");
                warn("");
                setRequest(crypto.randomUUID());
              }}
            >
              Ask privately
            </button>
          )}
          {result && (
            <p className="answer" role="status">
              {result}
            </p>
          )}
          {error && <p role="alert">{error}</p>}
        </div>
      )}
    </div>
  );
}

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
    } catch {
      warn("Couldn’t save. Check your local project and provider.");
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
              Switched back to drafts after three replies in a row were held
              for you.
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
