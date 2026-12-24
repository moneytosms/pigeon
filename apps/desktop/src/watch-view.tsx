import { useEffect, useRef, useState } from "react";
import {
  Check,
  Eye,
  FileDiff,
  GitBranch,
  Pause,
  Pencil,
  Pin,
  PinOff,
  Play,
  Radio,
  Send,
  Square,
  SquareTerminal,
  Trash2,
  X,
} from "lucide-react";
import type { API } from "./view-api.ts";
import { Sprite } from "./watch-sprite.tsx";
import { ProviderIcon, providerName } from "./provider-icon.tsx";
import { Button, Checkbox, Chip, EmptyState } from "./ui/components.tsx";
import {
  COLORS,
  ROW,
  NODE_HEIGHT,
  SPRITES,
  ago,
  changeCount,
  controlRequest,
  feedbackText,
  patchLines,
  doing,
  errorText,
  eventLabel,
  finishedCount,
  grouped,
  labelRequest,
  matches,
  layout,
  liveLine,
  spend,
  stateLabel,
  totalSpend,
  type GroupBy,
  type Changes,
  type ControlAction,
  type Patch,
  type LabelForm,
  type WatchAgent,
  type WatchView,
} from "./watch-model.ts";
import { formatCost } from "./usage-model.ts";
import "./watch.css";

const POLL_MS = 3000;
const PLUGIN = "claude plugin install pigeon --marketplace moneytosms/pigeon";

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

/** Share one poll between the attention badge, the running count and agent
 * alerts. It keeps polling while the window is hidden, more slowly, so an
 * agent that starts to need you can still raise an alert. */
export function useWatchCounts(api: API, seen?: (view: WatchView) => void) {
  const [count, set] = useState<{ needs: number; working: number }>();
  const listener = useRef(seen);
  listener.current = seen;
  useEffect(() => {
    let alive = true;
    let last = 0;
    const tick = async () => {
      const hidden = document.visibilityState !== "visible";
      if (hidden && !listener.current) return;
      if (hidden && Date.now() - last < 14_000) return;
      last = Date.now();
      try {
        const v = await api<WatchView>({ op: "watch" });
        if (!alive) return;
        set({ needs: v.needs_you, working: v.counts?.working ?? 0 });
        listener.current?.(v);
      } catch {
        if (alive) set(undefined);
      }
    };
    void tick();
    const timer = setInterval(tick, 5_000);
    document.addEventListener("visibilitychange", tick);
    return () => {
      alive = false;
      clearInterval(timer);
      document.removeEventListener("visibilitychange", tick);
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
    tags: (agent.own_tags ?? []).join(", "),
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
        clear ? { name: "", task: "", sprite: "", color: "" } : folder ? { ...form, tags: undefined } : form,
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
      {!folder && (
        <label>
          Tags
          <input
            value={form.tags ?? ""}
            placeholder="release, docs"
            onChange={(e) => edit({ ...form, tags: e.target.value })}
          />
        </label>
      )}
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

/** Open permission prompts with the whole request, answered here or in the
 * agent's own terminal, whichever comes first. */
function Asks({
  agent,
  api,
  update,
}: {
  agent: WatchAgent;
  api: API;
  update: (v: WatchView) => void;
}) {
  const [problem, warn] = useState("");
  const [busy, pending] = useState(false);
  const answer = async (action: "allow" | "deny", id: number) => {
    pending(true);
    warn("");
    try {
      update(await api<WatchView>(controlRequest(agent.key, action, { id })));
    } catch (e) {
      warn(errorText(e));
    } finally {
      pending(false);
    }
  };
  if (!agent.asks?.length && !problem) return null;
  return (
    <div className="watch-asks">
      {problem && <p role="alert">{problem}</p>}
      {agent.asks?.map((q) => (
        <section key={q.id} aria-label={`${agent.name} asks to use ${q.tool ?? "a tool"}`}>
          <strong>Allow {q.tool ?? "this tool"}?</strong>
          <pre dir="ltr" tabIndex={0}>{q.text}</pre>
          {q.cut && <p>Too long to show in full. Read and allow it in the agent’s terminal.</p>}
          <div className="row">
            {!q.cut && (
              <button className="primary" disabled={busy} onClick={() => void answer("allow", q.id)}>
                <Check /> Allow
              </button>
            )}
            <button disabled={busy} onClick={() => void answer("deny", q.id)}>
              <X /> Deny
            </button>
          </div>
        </section>
      ))}
    </div>
  );
}

/** Pause, stop, message and peek, for an agent whose hooks run in control
 * mode. Messages reach the agent at its next step; nothing goes to a room. */
function Controls({
  agent,
  now,
  api,
  update,
}: {
  agent: WatchAgent;
  now: number;
  api: API;
  update: (v: WatchView) => void;
}) {
  const [text, write] = useState("");
  const [problem, warn] = useState("");
  const [busy, pending] = useState(false);
  const [peek, setPeek] = useState<{ text: string | null; at?: number; cut?: boolean }>();
  const act = async (action: ControlAction, extra?: { text?: string; id?: number }) => {
    pending(true);
    warn("");
    try {
      update(await api<WatchView>(controlRequest(agent.key, action, extra)));
      if (action === "message") write("");
    } catch (e) {
      warn(errorText(e));
    } finally {
      pending(false);
    }
  };
  const look = async () => {
    warn("");
    try {
      setPeek(
        await api<{ text: string | null; at?: number; cut?: boolean }>({
          op: "watch_peek",
          key: agent.key,
        }),
      );
    } catch (e) {
      warn(errorText(e));
    }
  };
  const live = agent.state !== "done";
  return (
    <div className="watch-controls">
      {problem && <p role="alert">{problem}</p>}
      <div className="row">
        {live &&
          (agent.paused ? (
            <button disabled={busy} onClick={() => void act("resume")}>
              <Play /> Resume
            </button>
          ) : (
            <button
              disabled={busy}
              onClick={() => void act("pause")}
              title="Hold its next tool until you resume it"
            >
              <Pause /> Pause
            </button>
          ))}
        {live && (
          <button
            disabled={busy || agent.stopping}
            onClick={() => void act("stop")}
            title="End its current turn at the next step"
          >
            <Square /> {agent.stopping ? "Stopping…" : "Stop turn"}
          </button>
        )}
        {agent.peek && (
          <button onClick={() => void look()}>
            <Eye /> Peek
          </button>
        )}
      </div>
      {peek && (
        <figure className="watch-peek">
          <figcaption>
            Latest reply{peek.at ? ` · ${ago(now, peek.at)}` : ""}
            <button aria-label="Close" onClick={() => setPeek(undefined)}>
              <X />
            </button>
          </figcaption>
          <p dir="auto">{peek.text ?? "No reply yet."}</p>
          {peek.cut && <small>Showing the first 4,000 characters.</small>}
        </figure>
      )}
      {live && (
        <form
          className="watch-say"
          onSubmit={(e) => {
            e.preventDefault();
            void act("message", { text });
          }}
        >
          <label>
            Message this agent
            <textarea
              value={text}
              rows={2}
              maxLength={2000}
              placeholder="It reads this at its next step, or keeps going with it when its turn ends."
              onChange={(e) => write(e.target.value)}
            />
          </label>
          <button className="primary" disabled={busy || !text.trim()}>
            <Send /> Send
          </button>
        </form>
      )}
      {!!agent.notes?.length && (
        <ul className="watch-notes" aria-label="Waiting for the agent">
          {agent.notes.map((n) => (
            <li key={n.id}>
              <small>Waiting · {ago(now, n.at)}</small>
              <span dir="auto">{n.text}</span>
              <button disabled={busy} onClick={() => void act("cancel", { id: n.id })}>
                Cancel
              </button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

/** Files changed in an agent's folder, one patch at a time, with feedback
 * sent to the agent when its hooks run in control mode. Read-only. */
function Review({
  agent,
  api,
  update,
}: {
  agent: WatchAgent;
  api: API;
  update: (v: WatchView) => void;
}) {
  const [changes, setChanges] = useState<Changes>();
  const [patch, setPatch] = useState<Patch>();
  const [note, write] = useState("");
  const [problem, warn] = useState("");
  const [sent, done] = useState("");
  const load = async () => {
    warn("");
    try {
      setChanges(await api<Changes>({ op: "watch_changes", key: agent.key }));
    } catch (e) {
      warn(errorText(e));
    }
  };
  useEffect(() => {
    void load();
  }, [agent.key]);
  const open = async (file: string) => {
    warn("");
    done("");
    try {
      setPatch(await api<Patch>({ op: "watch_diff", key: agent.key, file }));
    } catch (e) {
      warn(errorText(e));
    }
  };
  const send = async (file: string) => {
    warn("");
    try {
      update(
        await api<WatchView>(
          controlRequest(agent.key, "message", { text: feedbackText(file, note) }),
        ),
      );
      write("");
      done(file);
    } catch (e) {
      warn(errorText(e));
    }
  };
  return (
    <div className="watch-review">
      {problem && <p role="alert">{problem}</p>}
      {!changes ? (
        <p role="status">Reading changes…</p>
      ) : changes.state === "unknown" ? (
        <p>Can’t read changes here: {changes.reason}.</p>
      ) : (
        <>
          <div className="row spread">
            <span>
              {changes.files.length} changed file{changes.files.length === 1 ? "" : "s"}
              {changes.withheld + changes.not_listed > 0 &&
                ` · ${changes.withheld + changes.not_listed} not shown`}
            </span>
            <button onClick={() => void load()}>Refresh</button>
          </div>
          <ul className="watch-files">
            {changes.files.map((f) => (
              <li key={f.path}>
                <button
                  aria-pressed={patch?.state === "known" && patch.path === f.path}
                  onClick={() => void open(f.path)}
                >
                  <span dir="auto">{f.path}</span>
                  <small>{changeCount(f)}</small>
                </button>
              </li>
            ))}
          </ul>
        </>
      )}
      {patch?.state === "unknown" && <p>Can’t show that patch: {patch.reason}.</p>}
      {patch?.state === "known" && (
        <>
          <pre className="watch-patch" aria-label={`Changes to ${patch.path}`}>
            {patchLines(patch.patch).map((l, i) => (
              <span key={i} className={`line ${l.kind}`}>
                {l.text || " "}
              </span>
            ))}
          </pre>
          {patch.cut && <small>Showing the first 256 KB.</small>}
          {agent.control && agent.state !== "done" ? (
            <form
              className="watch-say"
              onSubmit={(e) => {
                e.preventDefault();
                void send(patch.path);
              }}
            >
              <label>
                Feedback for the agent on {patch.path}
                <textarea
                  rows={2}
                  value={note}
                  onChange={(e) => write(e.target.value)}
                  placeholder="It reads this at its next step."
                />
              </label>
              <button className="primary" disabled={!note.trim()}>
                <Send /> Send feedback
              </button>
              {sent === patch.path && <small role="status">Sent. It waits for the agent’s next step.</small>}
            </form>
          ) : (
            agent.provider === "claude" &&
            !agent.control && (
              <p className="watch-hint">
                To send feedback from here, set up its hooks with{" "}
                <code>pigeon watch setup claude --control</code>.
              </p>
            )
          )}
        </>
      )}
    </div>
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
  const [reviewing, review] = useState(false);
  const [problem, warn] = useState("");
  const forget = async () => {
    try {
      update(await api<WatchView>({ op: "watch_forget", key: agent.key }));
      warn("");
    } catch (e) {
      warn(errorText(e));
    }
  };
  const jump = async () => {
    try {
      await api({ op: "watch_focus", key: agent.key });
      warn("");
    } catch (e) {
      warn(errorText(e));
    }
  };
  const pin = async () => {
    try {
      update(
        await api<WatchView>({
          op: "watch_label",
          key: agent.key,
          pinned: !agent.own_pinned,
        }),
      );
      warn("");
    } catch (e) {
      warn(errorText(e));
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
            <ProviderIcon id={agent.provider} /> {providerName(agent.provider)}
            {agent.place && ` · ${agent.place}`}
          </small>
        </button>
        {agent.usage && agent.usage.cost > 0 && (
          <small className="watch-cost" title="Estimated cost of this session">
            {formatCost(agent.usage.cost)}
          </small>
        )}
        <span className="watch-chip">{stateLabel(agent)}</span>
        <small className="watch-age" title="Last report">
          {ago(now, agent.last_at)}
        </small>
      </div>
      {doing(agent) && (
        <p className="watch-doing" dir="auto">
          {doing(agent)}
        </p>
      )}
      <Asks agent={agent} api={api} update={update} />
      {agent.task && (
        <p className="watch-task" dir="auto">
          {agent.task}
        </p>
      )}
      {(!!agent.tags?.length || (agent.pinned && !agent.parent)) && (
        <p className="watch-tags">
          {agent.pinned && !agent.parent && (
            <span className="watch-pinned" title="Pinned">
              <Pin />
            </span>
          )}
          {(agent.tags ?? []).map((t) => (
            <span key={t} className="watch-tag" dir="auto">
              #{t}
            </span>
          ))}
        </p>
      )}
      {open && (
        <div className="watch-more">
          {problem && <p role="alert">{problem}</p>}
          <div className="row watch-facts">
            {agent.branch && (
              <span className="row">
                <GitBranch /> {agent.branch}
              </span>
            )}
            <span>
              {agent.tools} tool call{agent.tools === 1 ? "" : "s"}
            </span>
            {agent.failures > 0 && <span>{agent.failures} failed</span>}
            {spend(agent.usage) && (
              <span title="Estimated from this session's local usage, helpers included">
                {spend(agent.usage)}
              </span>
            )}
            <span title={agent.folder}>
              {agent.folder.split("/").filter(Boolean).slice(-2).join("/")}
            </span>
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
              {!agent.parent && (
                <button onClick={() => void pin()} aria-pressed={!!agent.own_pinned}>
                  {agent.own_pinned ? <PinOff /> : <Pin />}{" "}
                  {agent.own_pinned ? "Unpin" : "Pin"}
                </button>
              )}
              {!agent.parent && agent.folder.startsWith("/") && (
                <button aria-expanded={reviewing} onClick={() => review(!reviewing)}>
                  <FileDiff /> Changes
                </button>
              )}
              {agent.terminal && agent.state !== "done" && (
                <button onClick={() => void jump()}>
                  <SquareTerminal /> Show terminal
                </button>
              )}
              {(agent.state === "done" ||
                agent.state === "failed" ||
                agent.fresh === "stale") && (
                <button onClick={() => void forget()}>
                  <Trash2 /> Forget
                </button>
              )}
            </div>
          )}
          {reviewing && <Review agent={agent} api={api} update={update} />}
          {!agent.parent &&
            (agent.control ? (
              <Controls agent={agent} now={now} api={api} update={update} />
            ) : (
              agent.provider === "claude" &&
              agent.state !== "done" && (
                <p className="watch-hint">
                  To answer, pause, stop, message or peek at this agent from here, install the plugin:{" "}
                  <code>{PLUGIN}</code>
                </p>
              )
            ))}
          {agent.steps.length > 0 && (
            <ol className="watch-steps" aria-label="Recent steps">
              {[...agent.steps].reverse().map((s, i) => (
                <li key={`${s.at}-${i}`}>
                  <small>{ago(now, s.at)}</small> {eventLabel(s.event, s.tool)}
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
        style={{
          display: "block",
          width: `${g.width}px`,
          height: `${g.height}px`,
        }}
        viewBox={`0 0 ${g.width} ${g.height}`}
        role="group"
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
              aria-label={`${n.label}, ${stateLabel(n.agent!)}, ${liveLine(n.agent!, view.now)}`}
              onClick={() => pick(n.id)}
              onKeyDown={(e) => {
                if (e.key === "Enter" || e.key === " ") { e.preventDefault(); pick(n.id); }
              }}
            >
              <rect
                x={n.x}
                y={n.y - NODE_HEIGHT / 2}
                width={220}
                height={NODE_HEIGHT}
                rx={8}
              />
              <foreignObject
                x={n.x + 8}
                y={n.y - ROW / 2 + 5}
                width="204"
                height="68"
              >
                <div className="watch-node-card">
                  <div className="watch-node-head">
                    <ProviderIcon id={n.agent!.provider} />
                    <strong title={n.label}>{n.label}</strong>
                  </div>
                  {/* State as a coloured dot plus words on the second line, so
                      the name keeps the whole first line. */}
                  <small className="watch-node-line">
                    <span
                      className="watch-node-state"
                      data-variant={
                        stateLabel(n.agent!) === "Needs you"
                          ? "warn"
                          : n.agent!.state === "working"
                            ? "ok"
                            : "muted"
                      }
                    >
                      {stateLabel(n.agent!)}
                    </span>
                    {n.agent!.needs_you
                      ? (n.agent!.why ?? "")
                      : liveLine(n.agent!, view.now)}
                  </small>
                </div>
              </foreignObject>
            </g>
          ),
        )}
      </svg>
    </div>
  );
}

export function AgentWatch({
  api,
  view: selectedView = "Live",
}: {
  api: API;
  view?: "Live" | "List" | "Timeline";
}) {
  const { view, set, problem } = useWatch(api);
  const tab = selectedView;
  const [finished, showFinished] = useState(false);
  const [query, search] = useState("");
  const [by, groupBy] = useState<GroupBy>(
    () => (localStorage.getItem("watch-group") as GroupBy | null) ?? "state",
  );
  const [actionProblem, warnAction] = useState("");
  const [open, setOpen] = useState<string>();
  const toggle = (key: string) => setOpen((k) => (k === key ? undefined : key));
  useEffect(() => {
    const close = (event: KeyboardEvent) => {
      if (event.key === "Escape") setOpen(undefined);
    };
    window.addEventListener("keydown", close);
    return () => window.removeEventListener("keydown", close);
  }, []);
  const clear = async () => {
    try {
      set(await api<WatchView>({ op: "watch_forget", key: "finished" }));
      warnAction("");
    } catch (e) {
      warnAction(errorText(e));
    }
  };
  const names = new Map(view?.agents.map((a) => [a.key, a]) ?? []);
  const hidden = view ? finishedCount(view) : 0;
  const filtered = view ? grouped(view, finished, by).map((section) => ({
    ...section,
    agents: section.agents.filter((a) => matches(a, query)),
  })).filter((section) => section.agents.length) : [];
  return (
    <section className="watch">
      {(problem || actionProblem) && <p role="alert">{problem || actionProblem}</p>}
      {!view ? (
        <p role="status">{problem ? "Could not read agents. Retrying…" : "Reading your agents…"}</p>
      ) : !view.agents.length ? (
        <EmptyState
          icon={<Radio />}
          action={
            tab === "Live" ? (
              <code className="watch-setup">{PLUGIN}</code>
            ) : undefined
          }
          title={
            tab === "Live"
              ? "No agents running"
              : tab === "List"
                ? "No agents to list"
                : "No recent activity"
          }
        >
          {tab === "Live"
            ? "For Claude Code, run this in a terminal and start a new session. For other agents, run pigeon watch setup codex (or generic). Hooks report step and tool names; a command is shown only while it waits for your answer, and never saved."
            : "Agents and their activity will appear here when available."}
        </EmptyState>
      ) : (
        <>
          <div className="watch-counts" role="status">
            <Chip variant="warn">
              <b>{view.needs_you}</b> needs you
            </Chip>
            <Chip variant="ok">
              <b>{view.counts.working ?? 0}</b> working
            </Chip>
            <Chip>
              <b>{view.counts.idle ?? 0}</b> your turn
            </Chip>
            <Chip>
              <b>{finishedCount(view)}</b> finished
            </Chip>
            {totalSpend(view) > 0 && (
              <Chip>
                <b>{formatCost(totalSpend(view))}</b> estimated
              </Chip>
            )}
          </div>
          {tab === "List" && (
            <div className="row watch-find">
              <label className="watch-search">Find an agent
                <input type="search" value={query} onChange={(e) => search(e.target.value)} placeholder="Name, task, folder, state or #tag" />
              </label>
              <label className="watch-group">Group by
                <select
                  value={by}
                  onChange={(e) => {
                    const next = e.target.value as GroupBy;
                    localStorage.setItem("watch-group", next);
                    groupBy(next);
                  }}
                >
                  <option value="state">State</option>
                  <option value="folder">Folder</option>
                  <option value="tag">Tag</option>
                </select>
              </label>
            </div>
          )}
          {(tab === "Live" || tab === "List") && (
            <div className="row spread">
              <span>{tab === "Live" ? "Live agents" : "Agents"}</span>
              <div className="row">
                <Checkbox
                  label={`Show finished${hidden > 0 && !finished ? ` (${hidden})` : ""}`}
                  checked={finished}
                  onChange={(e) => showFinished(e.target.checked)}
                />
                {hidden > 0 && (
                  <Button variant="ghost" onClick={() => void clear()}>
                    <Trash2 /> Clear finished
                  </Button>
                )}
              </div>
            </div>
          )}
          {tab === "Live" && (
            <>
              <div className="watch-live-layout">
                <GraphView
                  view={view}
                  finished={finished}
                  pick={toggle}
                  picked={open}
                />
                {open && names.get(open) && (
                  <aside className="watch-detail">
                    <header className="watch-detail-header">
                      <button
                        className="watch-detail-close"
                        aria-label="Close details"
                        onClick={() => setOpen(undefined)}
                      >
                        <X />
                      </button>
                    </header>
                    <ul>
                      <AgentCard
                        agent={names.get(open)!}
                        now={view.now}
                        api={api}
                        update={set}
                        open
                        toggle={() => toggle(open)}
                      />
                    </ul>
                  </aside>
                )}
              </div>
            </>
          )}
          {tab === "List" &&
            filtered.map((s) => (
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
          {tab === "List" && filtered.length === 0 && <p>{query ? "No agents match your search." : "No active agents. Show finished to see earlier work."}</p>}
          {tab === "Timeline" && (
            <ol className="watch-timeline">
              {view.timeline.length === 0 && <li>No recent activity.</li>}
              {view.timeline.map((s, i) => {
                const a = names.get(s.key);
                const date = new Date(s.at * 1000);
                const today = new Date(view.now * 1000);
                const day =
                  date.toDateString() === today.toDateString()
                    ? "Today"
                    : date.toDateString() ===
                        new Date(today.getTime() - 86400000).toDateString()
                      ? "Yesterday"
                      : date.toLocaleDateString();
                const prev =
                  i > 0 ? new Date(view.timeline[i - 1].at * 1000) : null;
                const prevDay =
                  prev?.toDateString() === today.toDateString()
                    ? "Today"
                    : prev?.toDateString() ===
                        new Date(today.getTime() - 86400000).toDateString()
                      ? "Yesterday"
                      : prev?.toLocaleDateString();
                return (
                  <li key={`${s.key}-${s.at}-${i}`}>
                    {day !== prevDay && <h4>{day}</h4>}
                    <div className="watch-timeline-row">
                      <small>
                        {date.toLocaleTimeString([], {
                          hour: "numeric",
                          minute: "2-digit",
                        })}
                      </small>
                      {a && <ProviderIcon id={a.provider} />}
                      <strong dir="auto">{a?.name ?? s.key}</strong>
                      <span>
                        {eventLabel(s.event, s.tool)}
                        {s.detail && ` · ${s.detail}`}
                      </span>
                    </div>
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
