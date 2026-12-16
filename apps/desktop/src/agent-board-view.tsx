import { useEffect, useState } from "react";
import type { API } from "./view-api.ts";
import {
  Button,
  Checkbox,
  Select,
  Spinner,
  TextArea,
} from "./ui/components.tsx";
import { ProviderIcon, providerName } from "./provider-icon.tsx";
import { ago, finishText, safeLink, METRICS } from "./board-model.ts";
import {
  agentError,
  PROVIDERS,
  quotaText,
  runText,
  scheduleText,
  unattendedText,
  type AgentBoardView,
  type AgentCard,
} from "./agent-board-model.ts";

function Card({ item }: { item: AgentCard }) {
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

const label = (name: string) =>
  METRICS.find((m) => m.name === name)?.label ?? name;

export function AgentBoard({ api }: { api: API }) {
  const [view, set] = useState<AgentBoardView>();
  const [problem, warn] = useState("");
  const [busy, pending] = useState(false);
  const [running, setRunning] = useState(false);
  const [wish, write] = useState<string>();
  const [provider, choose] = useState<string>();
  const [every, setEvery] = useState<number>();

  const run = async (req: Parameters<API>[0]) => {
    pending(true);
    warn("");
    try {
      const v = await api<AgentBoardView>(req);
      set(v);
      if (v.outcome === "unchanged")
        warn(
          "Nothing changed since the last design. Use Redo to make a new one.",
        );
      return v;
    } catch (e) {
      warn(agentError(e instanceof Error ? e.message : String(e)));
      return undefined;
    } finally {
      pending(false);
    }
  };

  useEffect(() => {
    let alive = true;
    api<AgentBoardView>({ op: "agent_board" }).then(
      (v) => alive && set(v),
      (e) => alive && warn(e instanceof Error ? e.message : String(e)),
    );
    return () => {
      alive = false;
    };
  }, [api]);

  if (!view) return <p>{problem || "Loading…"}</p>;
  const picked = provider ?? view.provider ?? "";
  const minutes = every ?? view.every;
  const draft = {
    ...view,
    every: minutes,
    runs_per_day: Math.floor(1440 / minutes),
  };

  const turnOn = async () => {
    const saved = await run({
      op: "agent_board_set",
      provider: picked,
      every: minutes,
    });
    if (saved)
      await run({
        op: "agent_board_set",
        enabled: true,
        accept: saved.runs_per_day,
      });
  };

  return (
    <div className="agent-board">
      <section aria-label="Agent board settings" className="agent-settings">
        <p>{scheduleText(view)}</p>
        {view.pending && <p>A timed redesign is due. Press Run now.</p>}
        <label>
          What should the board show?
          <TextArea
            dir="auto"
            maxLength={500}
            value={wish ?? view.instruction}
            placeholder="For example: what to work on next and what is stuck"
            onChange={(e) => write(e.target.value)}
          />
        </label>
        <div className="agent-footer">
          <Button
            variant="primary"
            type="button"
            disabled={busy || wish === undefined || wish === view.instruction}
            onClick={async () => {
              if (await run({ op: "agent_board_set", instruction: wish ?? "" }))
                write(undefined);
            }}
          >
            Save
          </Button>
        </div>
        <div className="agent-row">
          <label>
            Provider{" "}
            <Select
              label="Provider"
              value={picked}
              options={[
                { value: "", label: "Pick one", disabled: true },
                ...PROVIDERS.map((p) => ({
                  value: p,
                  label: providerName(p),
                  icon: <ProviderIcon id={p} />,
                })),
              ]}
              disabled={busy || view.enabled}
              onChange={choose}
            />
          </label>
          <label>
            Every{" "}
            <Select
              label="Every"
              value={String(minutes)}
              options={view.every_options.map((m) => ({
                value: String(m),
                label: `${m} minutes`,
              }))}
              disabled={busy || view.enabled}
              onChange={(v) => setEvery(Number(v))}
            />
          </label>
        </div>
        <small>
          {quotaText(draft, picked ? providerName(picked) : null)} It sends:{" "}
          {view.sends}
        </small>
        <div className="agent-row">
          {view.enabled ? (
            <button
              type="button"
              disabled={busy}
              onClick={() => run({ op: "agent_board_set", enabled: false })}
            >
              Turn off
            </button>
          ) : (
            <button type="button" disabled={busy || !picked} onClick={turnOn}>
              Turn on, up to {draft.runs_per_day} runs a day
            </button>
          )}
          <button
            type="button"
            disabled={busy || !picked}
            onClick={async () => {
              if (picked !== view.provider)
                await run({ op: "agent_board_set", provider: picked });
              setRunning(true);
              try {
                await run({ op: "agent_board_run" });
              } finally {
                setRunning(false);
              }
            }}
          >
            {running ? (
              <>
                <Spinner /> Running…
              </>
            ) : (
              "Run now"
            )}
          </button>
          {view.board && (
            <button
              type="button"
              disabled={busy || !picked}
              onClick={() => run({ op: "agent_board_run", force: true })}
            >
              Redo
            </button>
          )}
        </div>
        {view.provider && (
          <label className="agent-unattended">
            <Checkbox
              label="Let timed runs go without me"
              checked={Boolean(view.unattended_on)}
              disabled={busy}
              onChange={(e) =>
                e.target.checked
                  ? window.confirm(unattendedText(view)) &&
                    run({
                      op: "agent_board_set",
                      unattended: true,
                      accept: view.runs_per_day,
                    })
                  : run({ op: "agent_board_set", unattended: false })
              }
            />
          </label>
        )}
        {problem && <p role="alert">{problem}</p>}
      </section>

      {view.board ? (
        <section aria-label={view.board.title}>
          <h3 dir="auto">{view.board.title}</h3>
          <small>
            Designed {ago(view.spec_at)}
            {view.changed ? ". The board has changed since." : "."}
          </small>
          <div className="board-metrics">
            {view.board.lanes.map((lane) => (
              <section key={lane.name} aria-label={lane.name}>
                <h4 dir="auto">
                  {lane.name} ({lane.count})
                </h4>
                {lane.show.map((m) => (
                  <small key={m}>
                    {label(m)}:{" "}
                    {m === "percent"
                      ? `${lane.percent}%, ${lane.done} of ${lane.count}`
                      : m === "finish"
                        ? finishText(lane.metrics.finish)
                        : m === "prs"
                          ? (lane.metrics.prs ?? "not known")
                          : m === "blocked"
                            ? lane.metrics.blocked.count
                            : m === "quiet"
                              ? lane.metrics.quiet.count
                              : lane.metrics.closed
                                  .map((w) => w.count)
                                  .join(", ")}
                  </small>
                ))}
                {lane.groups.map((g) => (
                  <div key={g.name}>
                    {g.name && (
                      <strong>
                        {g.name.replace("_", " ")} ({g.count})
                      </strong>
                    )}
                    <ul>
                      {g.items.slice(0, 20).map((i) => (
                        <li key={i.key}>
                          <Card item={i} />
                        </li>
                      ))}
                    </ul>
                  </div>
                ))}
                {lane.missing_goals.map((g) => (
                  <small key={g} dir="auto">
                    No goal named {g} any more.
                  </small>
                ))}
              </section>
            ))}
          </div>
          {view.board.notes.length > 0 && (
            <ul aria-label="Notes from your agent">
              {view.board.notes.map((n, i) => (
                <li key={i} dir="auto">
                  From your agent: {n}
                </li>
              ))}
            </ul>
          )}
        </section>
      ) : (
        <p>No design yet. Pick a provider and press Run now.</p>
      )}

      {view.runs.length > 0 && (
        <details>
          <summary>Recent runs</summary>
          <ul>
            {view.runs.map((r) => (
              <li key={r.at + r.trigger + r.outcome}>
                {runText(r)}, {ago(r.at)}
              </li>
            ))}
          </ul>
        </details>
      )}
    </div>
  );
}
