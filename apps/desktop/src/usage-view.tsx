import { useEffect, useState } from "react";
import { Gauge, RefreshCw } from "lucide-react";
import { Page } from "./page.tsx";
import {
  Button,
  EmptyState,
  IconButton,
  Loading,
  Select,
  Segmented,
  Toggle,
} from "./ui/components.tsx";
import { ProviderIcon, providerName } from "./provider-icon.tsx";
import "./usage.css";
import type { API } from "./view-api.ts";
import { plainError } from "./capabilities.ts";
import {
  alertText,
  formatCost,
  formatShare,
  formatTokens,
  offsetNow,
  paceText,
  windowName,
  type UsageView,
  type RangeReport,
  type ProviderName,
} from "./usage-model.ts";
const COLORS: Record<ProviderName, string> = {
  claude: "#D97757",
  codex: "#F0F2F6",
};
const get = (key: string, fallback: string) =>
  localStorage.getItem(`usage-${key}`) ?? fallback;
export function Usage({ api }: { api: API }) {
  return (
    <Page title="Usage" icon={<Gauge />}>
      <UsageBody api={api} />
    </Page>
  );
}
function UsageBody({ api }: { api: API }) {
  const [view, setView] = useState<UsageView>(),
    [problem, warn] = useState(""),
    [busy, pending] = useState(false);
  const [range, setRange] = useState(get("range", "7d")),
    [metric, setMetric] = useState(get("metric", "cost")),
    [provider, setProvider] = useState(get("provider", "all")),
    [table, setTable] = useState("model"),
    [settings, setSettings] = useState(false),
    [hover, setHover] = useState(0);
  const load = async (refresh = false) => {
    pending(true);
    try {
      setView(
        await api<UsageView>({
          op: "usage",
          offset: offsetNow(),
          range,
          ...(provider !== "all" ? { provider } : {}),
          ...(refresh ? { refresh: true } : {}),
        }),
      );
      warn("");
    } catch (e) {
      warn(plainError(e));
    } finally {
      pending(false);
    }
  };
  useEffect(() => {
    localStorage.setItem("usage-range", range);
    localStorage.setItem("usage-metric", metric);
    localStorage.setItem("usage-provider", provider);
    void load();
  }, [range, provider]);
  const change = async (req: Record<string, boolean | number>) => {
    try {
      await api({ op: "usage_set", ...req });
      await load();
    } catch (e) {
      warn(plainError(e));
    }
  };
  if (!view) return <Loading label={problem || "Loading usage"} />;
  if (!view.enabled)
    return (
      <EmptyState
        icon={<Gauge />}
        title="Usage is off"
        action={
          <Button variant="primary" onClick={() => change({ enabled: true })}>
            Turn on usage
          </Button>
        }
      >
        Turn on usage to see tokens, costs and limits.
      </EmptyState>
    );
  const report = (view as Extract<UsageView, { enabled: true }>).range as
    RangeReport | undefined;
  const data = report;
  if (!data) return <Loading label="Loading usage" />;
  const totalTokens = data.totals.total,
    costMode = metric === "cost",
    amount = (tokens: number, cost: number) =>
      costMode ? formatCost(cost) : formatTokens(tokens);
  const vals = data.buckets.map((b) =>
    Object.entries(b.providers)
      .filter(([p]) => provider === "all" || p === provider)
      .reduce((s, [, c]) => s + (costMode ? c!.cost : c!.total), 0),
  );
  const max = Math.max(1, ...vals),
    points = vals
      .map(
        (v, i) =>
          `${(i / Math.max(1, vals.length - 1)) * 100},${100 - (v / max) * 90}`,
      )
      .join(" ");
  return (
    <div className="usage">
      <div className="usage-toolbar">
        <span className="hint">
          Estimated at API prices. Pro and Max plans aren't billed per token.
        </span>
        <div>
          <Select
            label="Provider"
            value={provider}
            onChange={setProvider}
            options={[
              { value: "all", label: "All providers" },
              {
                value: "claude",
                label: "Claude Code",
                icon: <ProviderIcon id="claude" />,
              },
              {
                value: "codex",
                label: "Codex",
                icon: <ProviderIcon id="codex" />,
              },
            ]}
          />
          <Segmented
            label="Range"
            value={range}
            onChange={setRange}
            options={[
              { value: "24h", label: "Past 24h" },
              { value: "7d", label: "7 days" },
              { value: "30d", label: "30 days" },
              { value: "90d", label: "90 days" },
            ]}
          />
          <Segmented
            label="Metric"
            value={metric}
            onChange={setMetric}
            options={[
              { value: "cost", label: "Cost" },
              { value: "tokens", label: "Tokens" },
              { value: "limits", label: "Limits" },
            ]}
          />
          <IconButton
            aria-label="Refresh usage"
            title="Refresh"
            icon={<RefreshCw size={16} />}
            disabled={busy}
            onClick={() => load(true)}
          />
        </div>
      </div>
      {problem && <p role="alert">{problem}</p>}
      {view.alerts.length > 0 && (
        <ul className="usage-alerts">
          {view.alerts.map((a, i) => (
            <li key={i}>{alertText(a)}</li>
          ))}
        </ul>
      )}
      {metric === "limits" ? (
        <section className="usage-card">
          <h2>Limits</h2>
          {view.limits.map((l) => (
            <div className="limit-row" key={l.provider + l.window_minutes}>
              <ProviderIcon id={l.provider} />
              <b>
                {providerName(l.provider)} · {windowName(l.window_minutes)}
              </b>
              <div className="limit-bar">
                <i style={{ width: `${Math.min(l.used_percent, 100)}%` }} />
              </div>
              <span>
                {Math.round(l.used_percent)}% used · {paceText(l.pace)}
              </span>
              <small>
                Resets {new Date(l.resets_at * 1000).toLocaleTimeString()}
              </small>
            </div>
          ))}
        </section>
      ) : (
        <>
          <div className="usage-overview">
            <section className="usage-card">
              <strong className="usage-total">
                {amount(totalTokens, data.totals.cost)}
              </strong>
              <span>{data.totals.sessions} sessions</span>
              {data.providers.map((p) => (
                <div className="provider-row" key={p.provider}>
                  <div>
                    <ProviderIcon id={p.provider} />
                    <b>{providerName(p.provider)}</b>
                    <small>{p.sessions} sessions</small>
                    <small>
                      {formatShare(p.share)} of {costMode ? "cost" : "tokens"} ·{" "}
                      {costMode ? formatTokens(p.total) : formatCost(p.cost)}
                      {p.unpriced > 0 ? " · partly unpriced" : ""}
                    </small>
                  </div>
                  <b>{amount(p.total, p.cost)}</b>
                </div>
              ))}
              <small>
                Usage reads Claude Code and Codex logs on this device.
              </small>
            </section>
            <section className="usage-card">
              <h2>
                {range === "24h" ? "Hourly" : "Daily"}{" "}
                {costMode ? "cost" : "processed tokens"}
              </h2>
              <div
                className="chart-wrap"
                tabIndex={0}
                aria-label="Usage chart"
                onKeyDown={(e) => {
                  if (e.key === "ArrowRight")
                    setHover(Math.min(vals.length - 1, hover + 1));
                  if (e.key === "ArrowLeft") setHover(Math.max(0, hover - 1));
                }}
                onMouseMove={(e) =>
                  setHover(
                    Math.min(
                      vals.length - 1,
                      Math.floor(
                        (e.nativeEvent.offsetX / e.currentTarget.clientWidth) *
                          vals.length,
                      ),
                    ),
                  )
                }
              >
                <svg viewBox="0 0 100 100" preserveAspectRatio="none">
                  <path
                    d={`M 0,100 L ${points} L 100,100 Z`}
                    fill="#8b8b8b"
                    opacity=".14"
                  />
                  <polyline
                    points={points}
                    fill="none"
                    stroke={COLORS.claude}
                    strokeWidth=".7"
                    vectorEffect="non-scaling-stroke"
                  />
                </svg>
                <span className="chart-tip" aria-live="polite">
                  {data.buckets[hover]?.start
                    ? new Date(
                        data.buckets[hover].start * 1000,
                      ).toLocaleDateString()
                    : ""}{" "}
                  ·{" "}
                  {costMode
                    ? formatCost(vals[hover] ?? 0)
                    : formatTokens(vals[hover] ?? 0)}
                </span>
              </div>
            </section>
          </div>
          <section className="usage-card">
            <h2>Totals</h2>
            <div className="usage-totals">
              {[
                ["Processed tokens", data.totals.total],
                [
                  "Cached input",
                  data.totals.tokens.cache_read +
                    data.totals.tokens.cache_5m +
                    data.totals.tokens.cache_1h,
                ],
                ["Uncached input", data.totals.tokens.input],
                ["Output", data.totals.tokens.output],
                ["Cache savings", data.totals.cache_savings],
              ].map(([l, v]) => (
                <div key={String(l)}>
                  <small>{l}</small>
                  <b
                    title={v === null ? "No priced model in range" : undefined}
                  >
                    {v === null
                      ? "Not available"
                      : l === "Cache savings"
                        ? formatCost(Number(v))
                        : formatTokens(Number(v))}
                  </b>
                </div>
              ))}
            </div>
          </section>
          <section className="usage-card">
            <div className="usage-heading">
              <h2>Breakdown</h2>
              <Segmented
                label="Breakdown"
                value={table}
                onChange={setTable}
                options={[
                  { value: "model", label: "Model" },
                  { value: "day", label: "Day" },
                ]}
              />
            </div>
            <table className="ui-table">
              <thead>
                <tr>
                  {(table === "model"
                    ? ["#", "Model", "Cost", "Share", "Tokens"]
                    : ["Date", "Sessions", "Cost", "Tokens"]
                  ).map((x) => (
                    <th key={x}>{x}</th>
                  ))}
                </tr>
              </thead>
              <tbody>
                {(table === "model" ? data.models : []).map((m, i) => (
                  <tr key={m.provider + m.model}>
                    <td>{i + 1}</td>
                    <td>
                      <ProviderIcon id={m.provider} /> {m.model}
                    </td>
                    <td>{m.cost === null ? "Unpriced" : formatCost(m.cost)}</td>
                    <td>{formatShare(m.share)}</td>
                    <td>{formatTokens(m.total)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </section>
        </>
      )}
      <div className="usage-settings">
        <Button onClick={() => setSettings(!settings)}>Usage settings</Button>
        {settings && (
          <section className="usage-card">
            <label>
              Usage collection{" "}
              <Toggle
                label="Usage collection"
                checked={view.settings.enabled}
                onChange={(v) => change({ enabled: v })}
              />
            </label>
            <label>
              Claude Code logs
              <Toggle
                label="Claude Code logs"
                checked={view.settings.claude}
                onChange={(v) => change({ claude: v })}
              />
            </label>
            <label>
              Codex logs
              <Toggle
                label="Codex logs"
                checked={view.settings.codex}
                onChange={(v) => change({ codex: v })}
              />
            </label>
            <label>
              Limit alerts
              <Toggle
                label="Limit alerts"
                checked={view.settings.limit_alert > 0}
                onChange={(v) => change({ limit_alert: v ? 80 : 0 })}
              />
            </label>
            <label>
              OTLP
              <Toggle
                label="OTLP"
                checked={view.settings.otel}
                onChange={(v) => change({ otel: v })}
              />
            </label>
          </section>
        )}
      </div>
    </div>
  );
}
