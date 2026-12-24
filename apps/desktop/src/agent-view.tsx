import { useEffect, useState } from "react";
import { Clock3, LockKeyhole } from "lucide-react";
import { ProviderIcon, providerName } from "./provider-icon.tsx";
import { Button, Select } from "./ui/components.tsx";
import { time, type API, type Provider, type Session } from "./view-api.ts";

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

export function readiness(p: Provider) {
  if (!p.installed) return "Not installed";
  if (p.signed_in === false) return "Sign in required";
  if (p.signed_in == null) return "Sign-in not verified";
  return p.approval_only ? "You review answers" : "Ready";
}

export function Agents({
  api,
  openSettings = () => {},
}: {
  api: API;
  openSettings?: () => void;
}) {
  const { all, problem, refresh } = useProviders(api);
  const [selected, choose] = useState("");
  const installed = all?.filter((p) => p.installed) ?? [];
  const provider = installed.find((p) => p.id === selected) ?? installed[0];
  return (
    <section className="owner-panel">
      <div className="row">
        <LockKeyhole />
        Only you can see this
      </div>
      <div className="row spread">
        <h2>Ask a session</h2>
        <button onClick={refresh}>Refresh</button>
      </div>
      {problem ? (
        <p role="alert">
          Couldn’t read local provider status. Check Pigeon and refresh.
        </p>
      ) : !all ? (
        <p>Checking installed providers…</p>
      ) : !installed.length ? (
        <p>
          No providers found.{" "}
          <button onClick={openSettings}>Open Settings</button>
        </p>
      ) : (
        <label className="agents-provider">
          Provider{" "}
          <Select
            label="Provider"
            value={provider?.id ?? ""}
            onChange={choose}
            options={installed.map((p) => ({
              value: p.id,
              label: providerName(p.id),
              icon: <ProviderIcon id={p.id} />,
              hint: p.approval_only
                ? "You review answers"
                : p.signed_in === false
                  ? "Sign in needed"
                  : "Ready",
            }))}
          />
        </label>
      )}
      {provider && (
        <ProjectInspector
          key={provider.id}
          api={api}
          provider={provider}
          openSettings={openSettings}
        />
      )}
    </section>
  );
}

function ProjectInspector({
  api,
  provider,
  openSettings,
}: {
  api: API;
  provider: Provider;
  openSettings: () => void;
}) {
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
      <div>
        <p>
          {provider.signed_in === false
            ? `${providerName(provider.id)} needs sign-in before it can answer.`
            : `${providerName(provider.id)} is still checking sign-in status.`}{" "}
          Run its sign-in command in Settings, then refresh.
        </p>
        <Button onClick={openSettings}>Open Settings</Button>
      </div>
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
          <small>
            Sent to {providerName(provider.id)}, never to your room.
          </small>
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
