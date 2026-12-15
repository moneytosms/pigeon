import { useEffect, useState } from "react";
import { Eye, GitBranch, Pencil, RefreshCw, Trash2 } from "lucide-react";
import type { API } from "./view-api.ts";
import { Sprite } from "./watch-sprite.tsx";
import {
  COLORS,
  ROW,
  SPRITES,
  ago,
  doing,
  errorText,
  hiddenFinished,
  labelRequest,
  layout,
  sections,
  stateLabel,
  type LabelForm,
  type WatchAgent,
  type WatchView,
} from "./watch-model.ts";
import "./watch.css";

type Tab = "Agents" | "Graph" | "Timeline";
const TABS: Tab[] = ["Agents", "Graph", "Timeline"];
const POLL_MS = 3000;

function useWatch(api: API) {
  const [view, set] = useState<WatchView>();
  const [problem, warn] = useState("");
  const load = async () => {
    try {
      set(await api<WatchView>({ op: "watch" }));
      warn("");
    } catch (e) {
      warn(errorText(e));
    }
  };
  useEffect(() => {
    let alive = true;
    const tick = () => {
      if (alive && document.visibilityState === "visible") void load();
    };
    tick();
    const timer = setInterval(tick, POLL_MS);
    document.addEventListener("visibilitychange", tick);
    return () => {
      alive = false;
      clearInterval(timer);
      document.removeEventListener("visibilitychange", tick);
    };
  }, []);
  return { view, set, problem, warn, load };
}

/** Count of agents that need the owner, for a navigation badge. */
export function useWatchCount(api: API) {
  const [count, set] = useState(0);
  useEffect(() => {
    let alive = true;
    const tick = async () => {
      if (document.visibilityState !== "visible") return;
      try {
        const v = await api<WatchView>({ op: "watch" });
        if (alive) set(v.needs_you);
      } catch {
        if (alive) set(0);
      }
    };
    void tick();
    const timer = setInterval(tick, 10_000);
    return () => {
      alive = false;
      clearInterval(timer);
    };
  }, [api]);
  return count;
}

function Editor({
  agent,
  api,
  done,
}: {
  agent: WatchAgent;
  api: API;
  done: (v?: WatchView) => void;
}) {
  const [form, edit] = useState<LabelForm>({
    name: agent.named ? agent.name : "",
    task: agent.task ?? "",
    sprite: agent.sprite,
    color: agent.color,
  });
  const [folder, everyone] = useState(false);
  const [problem, warn] = useState("");
  const [busy, pending] = useState(false);
  const save = async (clear = false) => {
    pending(true);
    warn("");
    try {
      const req = labelRequest(
        folder ? agent.folder : agent.key,
        clear ? { name: "", task: "", sprite: "", color: "" } : form,
        folder ? "folder" : "agent",
      );
      done(await api<WatchView>(req));
    } catch (e) {
      warn(errorText(e));
    } finally {
      pending(false);
    }
  };
  return (
    <form
      className="watch-editor"
      onSubmit={(e) => {
        e.preventDefault();
        void save();
      }}
    >
      <label>
        Name
        <input
          value={form.name}
          maxLength={40}
          placeholder={agent.name}
          onChange={(e) => edit({ ...form, name: e.target.value })}
        />
      </label>
      <label>
        Task
        <input
          value={form.task}
          maxLength={120}
          placeholder="What this agent is for"
          onChange={(e) => edit({ ...form, task: e.target.value })}
        />
      </label>
      <fieldset>
        <legend>Sprite</legend>
        <div className="watch-picks">
          {SPRITES.map((s) => (
            <button
              type="button"
              key={s}
              aria-label={s}
              aria-pressed={form.sprite === s}
              onClick={() => edit({ ...form, sprite: s })}
            >
              <Sprite sprite={s} color={form.color} size={28} />
            </button>
          ))}
        </div>
      </fieldset>
      <fieldset>
        <legend>Color</legend>
        <div className="watch-picks">
          {COLORS.map((c) => (
            <button
              type="button"
              key={c}
              aria-label={c}
              aria-pressed={form.color === c}
              className={`swatch swatch-${c}`}
              onClick={() => edit({ ...form, color: c })}
            />
          ))}
        </div>
      </fieldset>
      {!agent.parent && agent.folder && (
        <label className="row">
          <input
            type="checkbox"
            checked={folder}
            onChange={(e) => everyone(e.target.checked)}
          />
          Use for every agent that starts in {agent.place}
        </label>
      )}
      {problem && <p role="alert">{problem}</p>}
      <div className="row">
        <button className="primary" disabled={busy}>
          Save
        </button>
        <button type="button" disabled={busy} onClick={() => void save(true)}>
          Reset
        </button>
        <button type="button" onClick={() => done()}>
          Cancel
        </button>
      </div>
    </form>
  );
}

function AgentCard({
  agent,
  now,
  api,
  update,
  open,
  toggle,
}: {
  agent: WatchAgent;
  now: number;
  api: API;
  update: (v: WatchView) => void;
  open: boolean;
  toggle: () => void;
}) {
  const [editing, setEditing] = useState(false);
  const forget = async () => {
    try {
      update(await api<WatchView>({ op: "watch_forget", key: agent.key }));
    } catch {
      /* the next poll shows the current list */
    }
  };
  return (
    <li
      className={`watch-card state-${agent.state}${agent.needs_you ? " needs" : ""}${agent.parent ? " child" : ""}`}
    >
      <div className="row watch-head">
        <span className={`watch-avatar ${agent.fresh}`}>
          <Sprite sprite={agent.sprite} color={agent.color} />
        </span>
        <button className="watch-name" onClick={toggle} aria-expanded={open}>
          <strong dir="auto">{agent.name}</strong>
          <small>
            {agent.provider}
            {agent.place && ` · ${agent.place}`}
          </small>
        </button>
        <span className="watch-chip">{stateLabel(agent)}</span>
        <small className="watch-age" title="Last report">
          {ago(now, agent.last_at)}
        </small>
      </div>
      <p className="watch-doing" dir="auto">
        {doing(agent)}
      </p>
      {agent.task && (
        <p className="watch-task" dir="auto">
          {agent.task}
        </p>
      )}
      {open && (
        <div className="watch-more">
          <div className="row watch-facts">
            {agent.branch && (
              <span className="row">
                <GitBranch /> {agent.branch}
              </span>
            )}
            <span>{agent.tools} tool calls</span>
            {agent.failures > 0 && <span>{agent.failures} failed</span>}
            <span title={agent.folder}>{agent.folder}</span>
          </div>
          {editing ? (
            <Editor
              agent={agent}
              api={api}
              done={(v) => {
                if (v) update(v);
                setEditing(false);
              }}
            />
          ) : (
            <div className="row">
              <button onClick={() => setEditing(true)}>
                <Pencil /> Name and look
              </button>
              {(agent.state === "done" || agent.state === "failed" || agent.fresh === "stale") && (
                <button onClick={() => void forget()}>
                  <Trash2 /> Forget
                </button>
              )}
            </div>
          )}
          {agent.steps.length > 0 && (
            <ol className="watch-steps" aria-label="Recent steps">
              {[...agent.steps].reverse().map((s, i) => (
                <li key={`${s.at}-${i}`}>
                  <small>{ago(now, s.at)}</small> {s.event.replace("_", " ")}
                  {s.tool && ` · ${s.tool}`}
                  {s.detail && ` · ${s.detail}`}
                </li>
              ))}
            </ol>
          )}
        </div>
      )}
    </li>
  );
}

function GraphView({
  view,
  finished,
  pick,
  picked,
}: {
  view: WatchView;
  finished: boolean;
  pick: (key: string) => void;
  picked?: string;
}) {
  const g = layout(view, finished);
  const at = new Map(g.nodes.map((n) => [n.id, n]));
  if (!g.nodes.length) return <p>No running agents to draw.</p>;
  return (
    <div className="watch-graph">
      <svg
        width={g.width}
        height={g.height}
        viewBox={`0 0 ${g.width} ${g.height}`}
        role="img"
        aria-label="Agents by folder, with subagents to the right"
      >
        {g.edges.map((e) => {
          const a = at.get(e.from);
          const b = at.get(e.to);
          if (!a || !b) return null;
          const x1 = a.x + (a.kind === "folder" ? 170 : 200);
          const mid = (x1 + b.x) / 2;
          return (
            <path
              key={`${e.from}>${e.to}`}
              className={e.active ? "edge active" : "edge"}
              d={`M${x1},${a.y} C${mid},${a.y} ${mid},${b.y} ${b.x},${b.y}`}
            />
          );
        })}
        {g.nodes.map((n) =>
          n.kind === "folder" ? (
            <g key={n.id} className="node folder">
              <rect x={n.x} y={n.y - 16} width={170} height={32} rx={8} />
              <text x={n.x + 12} y={n.y + 5}>
                {n.label.length > 22 ? `${n.label.slice(0, 21)}…` : n.label}
              </text>
            </g>
          ) : (
            <g
              key={n.id}
              className={`node agent state-${n.agent!.state}${n.agent!.needs_you ? " needs" : ""}${picked === n.id ? " picked" : ""}`}
              tabIndex={0}
              role="button"
              aria-label={`${n.label}: ${stateLabel(n.agent!)}`}
              onClick={() => pick(n.id)}
              onKeyDown={(e) => {
                if (e.key === "Enter" || e.key === " ") pick(n.id);
              }}
            >
              <rect x={n.x} y={n.y - ROW / 2 + 6} width={200} height={ROW - 12} rx={10} />
              <Sprite sprite={n.agent!.sprite} color={n.agent!.color} size={30} x={n.x + 8} y={n.y - 15} />
              <text x={n.x + 46} y={n.y - 2}>
                {n.label.length > 19 ? `${n.label.slice(0, 18)}…` : n.label}
              </text>
              <text x={n.x + 46} y={n.y + 14} className="sub">
                {stateLabel(n.agent!)}
                {n.agent!.tool && n.agent!.state === "working" ? ` · ${n.agent!.tool}` : ""}
              </text>
            </g>
          ),
        )}
      </svg>
    </div>
  );
}

export function AgentWatch({ api }: { api: API }) {
  const { view, set, problem, load } = useWatch(api);
  const [tab, pick] = useState<Tab>("Agents");
  const [finished, showFinished] = useState(false);
  const [open, setOpen] = useState<string>();
  const toggle = (key: string) => setOpen((k) => (k === key ? undefined : key));
  const clear = async () => {
    try {
      set(await api<WatchView>({ op: "watch_forget", key: "finished" }));
    } catch {
      /* next poll */
    }
  };
  const names = new Map(view?.agents.map((a) => [a.key, a]) ?? []);
  const hidden = view ? hiddenFinished(view) : 0;
  return (
    <section className="watch" aria-labelledby="watch-title">
      <div className="row spread">
        <h2 id="watch-title" className="row">
          <Eye /> Watch
        </h2>
        <button onClick={() => void load()} aria-label="Refresh the watch">
          <RefreshCw />
        </button>
      </div>
      {problem && <p role="alert">{problem}</p>}
      {!view ? (
        <p>Reading your agents…</p>
      ) : !view.agents.length ? (
        <div className="watch-empty">
          <p>
            No agents have reported yet. Connect an agent once and every session shows up here,
            with who needs you first.
          </p>
          <p>
            In a terminal, run <code>pigeon watch setup claude</code> (or <code>codex</code>,{" "}
            <code>generic</code>) and paste what it prints into that agent’s settings. Hooks
            report the step and tool name only, never your prompts, commands or code.
          </p>
        </div>
      ) : (
        <>
          <p className="watch-counts" role="status">
            <b>{view.needs_you}</b> need you · <b>{view.counts.working ?? 0}</b> working ·{" "}
            <b>{view.counts.idle ?? 0}</b> your turn · <b>{(view.counts.done ?? 0) + (view.counts.failed ?? 0)}</b>{" "}
            finished
          </p>
          <div className="row spread">
            <div className="row" role="tablist" aria-label="Watch views">
              {TABS.map((t) => (
                <button
                  key={t}
                  role="tab"
                  aria-selected={tab === t}
                  aria-pressed={tab === t}
                  onClick={() => pick(t)}
                >
                  {t}
                </button>
              ))}
            </div>
            <div className="row">
              <label className="row">
                <input
                  type="checkbox"
                  checked={finished}
                  onChange={(e) => showFinished(e.target.checked)}
                />
                Show finished{hidden > 0 && !finished ? ` (${hidden})` : ""}
              </label>
              {hidden > 0 && (
                <button onClick={() => void clear()}>
                  <Trash2 /> Clear finished
                </button>
              )}
            </div>
          </div>
          {tab === "Agents" &&
            sections(view, finished).map((s) => (
              <div key={s.title} className="watch-section">
                <h3>{s.title}</h3>
                <ul>
                  {s.agents.map((a) => (
                    <AgentCard
                      key={a.key}
                      agent={a}
                      now={view.now}
                      api={api}
                      update={set}
                      open={open === a.key}
                      toggle={() => toggle(a.key)}
                    />
                  ))}
                </ul>
              </div>
            ))}
          {tab === "Graph" && (
            <>
              <GraphView view={view} finished={finished} pick={toggle} picked={open} />
              {open && names.get(open) && (
                <ul className="watch-section">
                  <AgentCard
                    agent={names.get(open)!}
                    now={view.now}
                    api={api}
                    update={set}
                    open
                    toggle={() => toggle(open)}
                  />
                </ul>
              )}
            </>
          )}
          {tab === "Timeline" && (
            <ol className="watch-timeline">
              {view.timeline.map((s, i) => {
                const a = names.get(s.key);
                return (
                  <li key={`${s.key}-${s.at}-${i}`} className="row">
                    {a && <Sprite sprite={a.sprite} color={a.color} size={22} />}
                    <small>{ago(view.now, s.at)}</small>
                    <strong dir="auto">{a?.name ?? s.key}</strong>
                    <span>
                      {s.event.replace("_", " ")}
                      {s.tool && ` · ${s.tool}`}
                      {s.detail && ` · ${s.detail}`}
                    </span>
                  </li>
                );
              })}
            </ol>
          )}
        </>
      )}
    </section>
  );
}
