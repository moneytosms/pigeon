import { useEffect, useState } from "react";
import {
  Check,
  LayoutDashboard,
  CircleDot,
  Circle,
  Plus,
  RefreshCw,
  Trash2,
} from "lucide-react";
import type { API } from "./view-api.ts";
import { Page } from "./page.tsx";
import "./board.css";
import { AgentBoard } from "./agent-board-view.tsx";
import { TeamBoard } from "./team-board-view.tsx";
import {
  addRequest,
  ago,
  errorText,
  finishBasis,
  finishText,
  heightsOf,
  METRICS,
  safeLink,
  stale,
  toggleMetric,
  type BoardItem,
  type BoardState,
  type BoardView,
  type GoalForm,
} from "./board-model.ts";

type Tab = "Progress" | "Kanban" | "Lanes" | "Activity" | "Metrics" | "Agent" | "Team";
const TABS: Tab[] = [
  "Progress",
  "Kanban",
  "Lanes",
  "Activity",
  "Metrics",
  "Agent",
  "Team",
];
const NEXT: Record<BoardState, BoardState> = {
  open: "in_progress",
  in_progress: "done",
  done: "open",
};
const POLL_MS = 30_000;

function Mark({ state }: { state: BoardState }) {
  if (state === "done") return <Check aria-label="Done" />;
  if (state === "in_progress") return <CircleDot aria-label="In progress" />;
  return <Circle aria-label="Open" />;
}

function Title({
  item,
}: {
  item: { title: string; url?: string | null; number?: number | null };
}) {
  const text = `${item.number ? `#${item.number} ` : ""}${item.title}`;
  const href = safeLink(item.url);
  return href ? (
    <a href={href} target="_blank" rel="noreferrer noopener" dir="auto">
      {text}
    </a>
  ) : (
    <span dir="auto">{text}</span>
  );
}

function Bar({ percent }: { percent: number }) {
  return (
    <div
      className="board-bar"
      role="progressbar"
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={percent}
    >
      <span style={{ width: `${Math.min(100, Math.max(0, percent))}%` }} />
    </div>
  );
}

export function Board({ api }: { api: API }) {
  return (
    <Page title="Board" icon={<LayoutDashboard />}>
      <BoardBody api={api} />
    </Page>
  );
}

function BoardBody({ api }: { api: API }) {
  const [view, set] = useState<BoardView>();
  const [tab, pick] = useState<Tab>("Progress");
  const [problem, warn] = useState("");
  const [busy, pending] = useState(false);
  const [adding, showAdd] = useState(false);
  const [form, edit] = useState<GoalForm>({
    source: "milestone",
    repo: "",
    target: "",
    name: "",
  });
  const [draft, write] = useState<Record<string, string>>({});

  const run = async (req: Parameters<API>[0]) => {
    pending(true);
    warn("");
    try {
      set(await api<BoardView>(req));
      return true;
    } catch (e) {
      warn(e instanceof Error ? e.message : String(e));
      return false;
    } finally {
      pending(false);
    }
  };

  useEffect(() => {
    let alive = true;
    const load = () =>
      api<BoardView>({ op: "board" }).then(
        (v) => {
          if (!alive) return;
          set(v);
          // The first open of a stale board waits for one real check.
          if (stale(v) && !v.refreshing) {
            api<BoardView>({ op: "board_refresh" }).then(
              (fresh) => alive && set(fresh),
              () => undefined,
            );
          }
        },
        (e) => alive && warn(e instanceof Error ? e.message : String(e)),
      );
    load();
    const timer = setInterval(() => {
      api<BoardView>({ op: "board" }).then(
        (v) => alive && set(v),
        () => undefined,
      );
    }, POLL_MS);
    return () => {
      alive = false;
      clearInterval(timer);
    };
  }, [api]);

  const submit = async () => {
    const req = addRequest(form);
    if (typeof req === "string") return warn(req);
    if (await run(req)) {
      showAdd(false);
      edit({ ...form, target: "", name: "" });
      if (form.source !== "list") run({ op: "board_refresh" });
    }
  };

  if (!view)
    return problem ? <p role="alert">{problem}</p> : <p>Loading the board…</p>;

  const lists = new Set(
    view.goals.filter((g) => g.source === "list").map((g) => g.id),
  );
  const setState = (
    goal: string,
    item: BoardItem,
    state: BoardState | "delete",
  ) => run({ op: "board_check", goal, item: item.key, state });

  const addForm = (
    <form
      className="board-add"
      onSubmit={(e) => {
        e.preventDefault();
        submit();
      }}
    >
      <label>
        Source
        <select
          value={form.source}
          onChange={(e) =>
            edit({ ...form, source: e.target.value as GoalForm["source"] })
          }
        >
          <option value="milestone">GitHub milestone</option>
          <option value="project">GitHub Projects board</option>
          <option value="label">GitHub label</option>
          <option value="repo">Whole repository</option>
          <option value="list">A list kept in Pigeon</option>
        </select>
      </label>
      {form.source !== "list" && (
        <label>
          {form.source === "project" ? "Owner" : "Repository"}
          <input
            value={form.repo}
            maxLength={140}
            placeholder={
              form.source === "project" ? "user or organization" : "owner/name"
            }
            onChange={(e) => edit({ ...form, repo: e.target.value })}
          />
        </label>
      )}
      {(form.source === "milestone" ||
        form.source === "label" ||
        form.source === "project") && (
        <label>
          {form.source === "milestone"
            ? "Milestone title"
            : form.source === "label"
              ? "Label"
              : "Project number"}
          <input
            value={form.target}
            maxLength={255}
            inputMode={form.source === "project" ? "numeric" : undefined}
            onChange={(e) => edit({ ...form, target: e.target.value })}
          />
        </label>
      )}
      <label>
        {form.source === "list" ? "List name" : "Name on the board (optional)"}
        <input
          value={form.name}
          maxLength={80}
          onChange={(e) => edit({ ...form, name: e.target.value })}
        />
      </label>
      <p className="hint">
        GitHub goals use your signed-in GitHub CLI and only read. A roadmap file
        can be added with <code>pigeon board add file PATH</code>.
      </p>
      <div className="row">
        <button type="submit" disabled={busy}>
          Add goal
        </button>
        <button type="button" onClick={() => showAdd(false)}>
          Cancel
        </button>
      </div>
    </form>
  );

  const empty = view.goals.length === 0;
  return (
    <div className="board">
      <div className="row spread">
        <div role="tablist" aria-label="Board views" className="board-tabs">
          {TABS.map((t) => (
            <button
              key={t}
              role="tab"
              aria-selected={tab === t}
              disabled={empty}
              onClick={() => pick(t)}
            >
              {t}
            </button>
          ))}
        </div>
        <div className="row">
          <button
            aria-label="Check now"
            title="Check now"
            disabled={busy || view.refreshing}
            onClick={() => run({ op: "board_refresh" })}
          >
            <RefreshCw />
          </button>
          <button
            aria-label="Add a goal"
            title="Add a goal"
            onClick={() => showAdd(!adding)}
          >
            <Plus />
          </button>
        </div>
      </div>
      {problem && <p role="alert">{problem}</p>}
      {adding && addForm}
      {empty && !adding && (
        <p>
          Add a milestone, Projects board, label or your own list, and your
          progress shows here.
        </p>
      )}

      {!empty && tab === "Progress" && (
        <div className="board-progress">
          {view.progress.lanes.map((l) => (
            <div key={l.goal + l.name} className="board-lane-row">
              <div className="row spread">
                <strong dir="auto">{l.name}</strong>
                <span>
                  {l.percent}% · {l.done}/{l.total} done
                  {l.in_progress > 0 && ` · ${l.in_progress} in progress`}
                </span>
              </div>
              <Bar percent={l.percent} />
              {l.error && <p className="board-error">{errorText(l.error)}</p>}
            </div>
          ))}
          <div className="board-lane-row overall">
            <div className="row spread">
              <strong>Overall</strong>
              <span>
                {view.progress.overall.percent}% · {view.progress.overall.done}/
                {view.progress.overall.total} done
              </span>
            </div>
            <Bar percent={view.progress.overall.percent} />
          </div>
        </div>
      )}

      {!empty && tab === "Kanban" && (
        <div className="board-kanban">
          {view.kanban.columns.map((c) => (
            <section key={c.state} aria-label={c.title}>
              <h3>
                {c.title} · {c.count}
              </h3>
              {c.items.map((card) => (
                <div className="board-card" key={card.goal + card.key}>
                  <Title item={card} />
                  <small dir="auto">{card.lane}</small>
                </div>
              ))}
              {c.count > c.items.length && (
                <small>and {c.count - c.items.length} more</small>
              )}
            </section>
          ))}
        </div>
      )}

      {!empty && tab === "Lanes" && (
        <div className="board-lanes">
          {view.lanes.map((lane) => {
            const own = lists.has(lane.goal);
            return (
              <section key={lane.goal + lane.name} aria-label={lane.name}>
                <div className="row spread">
                  <h3 dir="auto">{lane.name}</h3>
                  {view.goals.some((g) => g.id === lane.goal) && (
                    <button
                      aria-label={`Remove ${lane.name}`}
                      title="Remove from the board"
                      onClick={() => {
                        if (confirm(`Remove "${lane.name}" from the board?`))
                          run({ op: "board_remove", goal: lane.goal });
                      }}
                    >
                      <Trash2 />
                    </button>
                  )}
                </div>
                {lane.error && (
                  <p className="board-error">{errorText(lane.error)}</p>
                )}
                <ul>
                  {lane.items.map((item) => (
                    <li key={item.key}>
                      {own ? (
                        <button
                          className="board-mark"
                          aria-label={`Mark ${item.title} as ${NEXT[item.state].replace("_", " ")}`}
                          onClick={() =>
                            setState(lane.goal, item, NEXT[item.state])
                          }
                        >
                          <Mark state={item.state} />
                        </button>
                      ) : (
                        <Mark state={item.state} />
                      )}
                      <Title item={item} />
                      {own && (
                        <button
                          aria-label={`Delete ${item.title}`}
                          onClick={() => setState(lane.goal, item, "delete")}
                        >
                          <Trash2 />
                        </button>
                      )}
                    </li>
                  ))}
                </ul>
                {own && (
                  <form
                    className="row"
                    onSubmit={(e) => {
                      e.preventDefault();
                      const text = (draft[lane.goal] ?? "").trim();
                      if (!text) return;
                      run({ op: "board_item", goal: lane.goal, text }).then(
                        (ok) => ok && write({ ...draft, [lane.goal]: "" }),
                      );
                    }}
                  >
                    <input
                      aria-label={`Add to ${lane.name}`}
                      placeholder="Add an item"
                      maxLength={200}
                      value={draft[lane.goal] ?? ""}
                      onChange={(e) =>
                        write({ ...draft, [lane.goal]: e.target.value })
                      }
                    />
                    <button type="submit" disabled={busy}>
                      Add
                    </button>
                  </form>
                )}
              </section>
            );
          })}
        </div>
      )}

      {tab === "Agent" && <AgentBoard api={api} />}
      {tab === "Team" && <TeamBoard api={api} />}

      {!empty && tab === "Metrics" && (
        <div className="board-metrics">
          {(view.metrics ?? []).map((m) => {
            const lane = view.progress.lanes.find(
              (l) => l.goal === m.goal && l.name === m.name,
            );
            const bars = heightsOf(m.closed.map((w) => w.count));
            return (
              <section key={m.goal + m.name} aria-label={m.name}>
                <h3 dir="auto">{m.name}</h3>
                {m.show.includes("percent") && lane && (
                  <div>
                    {lane.percent}% done · {lane.done}/{lane.total}
                    <Bar percent={lane.percent} />
                  </div>
                )}
                {m.show.includes("finish") && (
                  <div>
                    <strong>Estimated finish: {finishText(m.finish)}</strong>
                    <small>{finishBasis(m.finish)}</small>
                  </div>
                )}
                {m.guess && (
                  <div>
                    <span dir="auto">Guess: {m.guess.text}</span>
                    <small>Someone's guess, not an estimate.</small>
                  </div>
                )}
                {m.show.includes("closed") && (
                  <div>
                    <span>Closed per week</span>
                    <div
                      className="board-weeks"
                      role="img"
                      aria-label={`Closed per week, oldest first: ${m.closed.map((w) => w.count).join(", ")}`}
                    >
                      {m.closed.map((w, i) => (
                        <div key={w.start} title={`${w.count}`}>
                          <span style={{ height: `${bars[i]}%` }} />
                        </div>
                      ))}
                    </div>
                  </div>
                )}
                {m.show.includes("prs") && m.prs != null && (
                  <div>
                    {m.prs} open pull request{m.prs === 1 ? "" : "s"}
                  </div>
                )}
                {(["blocked", "quiet"] as const)
                  .filter((k) => m.show.includes(k))
                  .map((k) => (
                    <div key={k}>
                      {k === "blocked"
                        ? `${m.blocked.count} blocked`
                        : `${m.quiet.count} quiet for ${m.quiet.days}+ days`}
                      {m[k].items.length > 0 && (
                        <ul>
                          {m[k].items.map((i) => (
                            <li key={i.key}>
                              <Title item={i} />
                            </li>
                          ))}
                        </ul>
                      )}
                    </div>
                  ))}
                <details>
                  <summary>Show on this lane</summary>
                  {METRICS.map((x) => (
                    <label key={x.name}>
                      <input
                        type="checkbox"
                        checked={m.show.includes(x.name)}
                        disabled={busy}
                        onChange={() =>
                          run({
                            op: "board_metrics",
                            goal: m.goal,
                            metrics: toggleMetric(m.show, x.name),
                          })
                        }
                      />{" "}
                      {x.label}
                    </label>
                  ))}
                </details>
              </section>
            );
          })}
        </div>
      )}

      {!empty && tab === "Activity" && (
        <ul className="board-activity">
          {view.activity.length === 0 && <li>No recent activity.</li>}
          {view.activity.map((a) => (
            <li key={a.goal + a.key}>
              <small>{ago(a.at)}</small>
              <span>
                {a.event === "done"
                  ? "Done"
                  : a.event === "in_progress"
                    ? "In progress"
                    : "Updated"}
              </span>
              <Title item={a} />
              <small dir="auto">{a.lane}</small>
            </li>
          ))}
        </ul>
      )}

      <p className="hint">
        {view.refreshing
          ? "Checking…"
          : view.fetched_at
            ? `Checked ${ago(view.fetched_at)}.`
            : ""}
      </p>
    </div>
  );
}
