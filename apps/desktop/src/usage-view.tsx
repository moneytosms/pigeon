import { useEffect, useState } from "react";
import { Gauge, RefreshCw } from "lucide-react";
import { Page, PageEmpty } from "./page.tsx";
import "./usage.css";
import type { API } from "./view-api.ts";
import {
  alertText,
  compact,
  dollars,
  heights,
  offsetNow,
  paceText,
  tokenCount,
  windowName,
  type UsageView,
} from "./usage-model.ts";

const POLL_MS = 60_000;

export function Usage({ api }: { api: API }) {
  return (
    <Page title="Usage" icon={<Gauge />} narrow>
      <UsageBody api={api} />
    </Page>
  );
}

function UsageBody({ api }: { api: API }) {
  const [view, set] = useState<UsageView>();
  const [problem, warn] = useState("");
  const [busy, pending] = useState(false);

  const load = async (refresh = false) => {
    pending(true);
    try {
      set(
        await api<UsageView>({
          op: "usage",
          offset: offsetNow(),
          days: 14,
          ...(refresh ? { refresh: true } : {}),
        }),
      );
      warn("");
    } catch (e) {
      warn(e instanceof Error ? e.message : String(e));
    } finally {
      pending(false);
    }
  };
  const change = async (req: Record<string, boolean | number>) => {
    try {
      await api({ op: "usage_set", ...req });
      await load();
    } catch (e) {
      warn(e instanceof Error ? e.message : String(e));
    }
  };

  useEffect(() => {
    void load();
    const timer = setInterval(() => void load(), POLL_MS);
    return () => clearInterval(timer);
  }, []);

  if (!view) return <PageEmpty>{problem || "Reading usage…"}</PageEmpty>;
  if (!view.enabled)
    return (
      <div className="board">
        {problem && <p role="alert">{problem}</p>}
        <p>
          See tokens, an estimated cost, your limits and teammate asks. Pigeon
          reads the Claude Code and Codex logs already on this computer. It
          calls no model and sends nothing anywhere.
        </p>
        <button className="primary" onClick={() => change({ enabled: true })}>
          Turn on usage
        </button>
      </div>
    );

  const days = view.days;
  const bars = heights(days.map((d) => d.cost || tokenCount(d.tokens)));
  return (
    <div className="board usage">
      <div className="row spread">
        <span className="hint">
          Estimated at API prices. Pro and Max plans aren't billed per token.
        </span>
        <button
          aria-label="Check now"
          title="Check now"
          disabled={busy}
          onClick={() => load(true)}
        >
          <RefreshCw />
        </button>
      </div>
      {problem && <p role="alert">{problem}</p>}
      {view.alerts.length > 0 || view.asks?.alert ? (
        <ul className="usage-alerts" role="status">
          {view.alerts.map((a, i) => (
            <li key={i}>{alertText(a)}</li>
          ))}
          {view.asks?.alert && (
            <li>
              {Math.round(view.asks.failure_percent ?? 0)}% of recent teammate
              asks failed
            </li>
          )}
        </ul>
      ) : null}

      <div className="usage-tiles">
        {(
          [
            ["Today", view.today],
            ["Last 7 days", view.week],
          ] as const
        ).map(([label, t]) => (
          <section key={label}>
            <h3>{label}</h3>
            <strong>{dollars(t.cost)}</strong>
            <span>
              {compact(tokenCount(t.tokens))} tokens · {t.calls} calls
            </span>
            {t.unpriced > 0 && (
              <small>+{compact(t.unpriced)} tokens without a price</small>
            )}
          </section>
        ))}
        {view.block?.active && (
          <section>
            <h3>This 5-hour block</h3>
            <strong>{dollars(view.block.cost)}</strong>
            <span>
              {dollars(view.block.cost_per_hour)}/hour ·{" "}
              {dollars(view.block.projected_cost)} at this pace
            </span>
          </section>
        )}
      </div>

      {view.limits.length > 0 && (
        <section className="board-progress">
          <h3>Limits</h3>
          {view.limits.map((l) => (
            <div
              key={l.provider + l.window_minutes}
              className="board-lane-row"
            >
              <div className="row spread">
                <strong>
                  {l.provider} · {windowName(l.window_minutes)}
                </strong>
                <span>
                  {Math.round(l.used_percent)}% used ·{" "}
                  {Math.round(l.elapsed_percent)}% of the window gone ·{" "}
                  {paceText(l.pace)}
                </span>
              </div>
              <div
                className="board-bar"
                role="progressbar"
                aria-valuemin={0}
                aria-valuemax={100}
                aria-valuenow={Math.round(l.used_percent)}
              >
                <span style={{ width: `${Math.min(100, l.used_percent)}%` }} />
              </div>
            </div>
          ))}
        </section>
      )}

      <section>
        <h3>Last {days.length} days</h3>
        <div className="usage-chart" role="img" aria-label="Daily usage">
          {days.map((d, i) => (
            <div
              key={d.start}
              title={`${d.label}: ${dollars(d.cost)}, ${compact(tokenCount(d.tokens))} tokens`}
            >
              <span style={{ height: `${bars[i]}%` }} />
            </div>
          ))}
        </div>
      </section>

      {view.models.length > 0 && (
        <section>
          <h3>Models</h3>
          <ul className="board-activity">
            {view.models.slice(0, 8).map((m) => (
              <li key={m.provider + m.model}>
                <span dir="auto">{m.model}</span>
                <span>
                  {compact(tokenCount(m.tokens))} tokens ·{" "}
                  {m.priced ? dollars(m.cost) : "no price"}
                </span>
              </li>
            ))}
          </ul>
        </section>
      )}

      {view.asks && view.asks.asked > 0 && (
        <section>
          <h3>Teammate asks, 7 days</h3>
          <p>
            {view.asks.asked} asked · {view.asks.sent} sent (
            {view.asks.automatic} automatic) · {view.asks.declined} declined ·{" "}
            {view.asks.failed} failed
            {view.asks.average_draft_secs != null &&
              ` · drafts in about ${Math.max(1, Math.round(view.asks.average_draft_secs / 60))} min`}
          </p>
        </section>
      )}

      <details>
        <summary>Settings</summary>
        <label>
          <input
            type="checkbox"
            checked={view.settings.claude}
            onChange={(e) => change({ claude: e.target.checked })}
          />{" "}
          Claude Code logs
        </label>
        <label>
          <input
            type="checkbox"
            checked={view.settings.codex}
            onChange={(e) => change({ codex: e.target.checked })}
          />{" "}
          Codex logs
        </label>
        <p className="hint">
          For Claude Code's own metrics, run <code>pigeon usage otel on</code>{" "}
          in a terminal.
        </p>
        <button onClick={() => change({ enabled: false })}>
          Turn off usage
        </button>
      </details>
      {view.truncated && (
        <small>Only the most recent log files were read.</small>
      )}
    </div>
  );
}
