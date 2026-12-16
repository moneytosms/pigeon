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
  formatCost,
  formatShare,
  formatTokens,
  offsetNow,
  paceText,
  providerDetail,
  windowName,
  type UsageView,
  type RangeReport,
  PROVIDERS,
  type ProviderName,
} from "./usage-model.ts";
const COLORS: Record<ProviderName, string> = {
  claude: "#D97757",
  codex: "#F0F2F6",
  antigravity: "#8B80E8",
  opencode: "#6FA3C7",
};
const get = (key: string, fallback: string) =>
  localStorage.getItem(`usage-${key}`) ?? fallback;
export function Usage({ api }: { api: API }) {
  const [range, setRange] = useState(get("range", "7d")),
    [metric, setMetric] = useState(get("metric", "cost")),
    [provider, setProvider] = useState(get("provider", "all")),
    [busy, setBusy] = useState(false);
  const refresh = () => window.dispatchEvent(new CustomEvent("usage-refresh"));
  return (
    <Page
      title="Usage"
      icon={<Gauge />}
      actions={
        <div className="usage-controls">
          <Select
            label="Provider"
            value={provider}
            onChange={setProvider}
            options={[
              { value: "all", label: "All providers" },
              ...PROVIDERS.map((id) => ({
                value: id,
                label: providerName(id),
                icon: <ProviderIcon id={id} />,
              })),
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
            onClick={refresh}
          />
        </div>
      }
    >
      <UsageBody
        api={api}
        range={range}
        metric={metric}
        provider={provider}
        setBusy={setBusy}
      />
    </Page>
  );
}
function UsageBody({
  api,
  range,
  metric,
  provider,
  setBusy,
}: {
  api: API;
  range: string;
  metric: string;
  provider: string;
  setBusy: (v: boolean) => void;
}) {
  const [view, setView] = useState<UsageView>(),
    [problem, warn] = useState(""),
    [table, setTable] = useState("model"),
    [settings, setSettings] = useState(false),
    [hover, setHover] = useState(0),
    [chartActive, setChartActive] = useState(false);
  const load = async (refresh = false) => {
    setBusy(true);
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
      setBusy(false);
    }
  };
  useEffect(() => {
    localStorage.setItem("usage-range", range);
    localStorage.setItem("usage-metric", metric);
    localStorage.setItem("usage-provider", provider);
    void load();
  }, [range, provider]);
  useEffect(() => {
    const handler = () => void load(true);
    window.addEventListener("usage-refresh", handler);
    return () => window.removeEventListener("usage-refresh", handler);
  }, [range, provider]);
  const change = async (req: Record<string, boolean | number>) => {
    try {
      await api({ op: "usage_set", ...req });
      window.dispatchEvent(new Event("usage-change"));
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
  const shownProviders: ProviderName[] =
    provider === "all"
      ? data.providers.map((p) => p.provider)
      : [provider as ProviderName];
  // In cost mode a provider with no priced calls has no cost line to draw.
  const series = shownProviders
    .filter(
      (name) =>
        !costMode ||
        !data.providers.some(
          (p) => p.provider === name && p.total > 0 && p.unpriced >= p.total,
        ),
    )
    .map((name) => ({
      name,
      values: data.buckets.map((b) => {
        const cell = b.providers[name];
        return cell ? (costMode ? cell.cost : cell.total) : 0;
      }),
    }));
  const values = series.flatMap((line) => line.values);
  const ceiling = niceCeiling(Math.max(0, ...values));
  const x = (i: number) => 8 + (i / Math.max(1, data.buckets.length - 1)) * 88;
  const y = (v: number) => 92 - (v / ceiling) * 84;
  const chartPaths = series.map((line) => ({
    ...line,
    path: monotonePath(line.values.map((v, i) => [x(i), y(v)] as const)),
  }));
  const bucketLabel = (start: number) =>
    new Date(start * 1000).toLocaleDateString(
      undefined,
      range === "24h"
        ? { hour: "numeric" }
        : { month: "short", day: "numeric" },
    );
  const topShare = Math.max(0, ...data.models.map((m) => m.share));
  const totalCost = data.providers.reduce((sum, row) => sum + row.cost, 0);
  const tokenTypes = [
    ["Input", data.totals.tokens.input],
    ["Cache read", data.totals.tokens.cache_read],
    ["Cache write", data.totals.tokens.cache_5m + data.totals.tokens.cache_1h],
    ["Output", data.totals.tokens.output],
  ] as const;
  const tokenSum = tokenTypes.reduce((n, [, v]) => n + v, 0);
  return (
    <div className="usage">
      {problem && <p role="alert">{problem}</p>}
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
                Resets{" "}
                {new Date(l.resets_at * 1000).toLocaleString([], {
                  weekday: "short",
                  hour: "numeric",
                  minute: "2-digit",
                })}
              </small>
            </div>
          ))}
        </section>
      ) : (
        <>
          <div className="usage-overview">
            <section className="usage-card">
              <strong className="usage-total">
                {costMode &&
                totalTokens > 0 &&
                data.totals.unpriced >= totalTokens
                  ? "Unpriced"
                  : amount(totalTokens, data.totals.cost)}
              </strong>
              <span>{plural(data.totals.sessions, "session")}</span>
              {data.providers.map((p) => (
                <div className="provider-row" key={p.provider}>
                  <i
                    className="provider-dot"
                    style={{ background: COLORS[p.provider] }}
                  />
                  <ProviderIcon id={p.provider} />
                  <span>
                    <b>{providerName(p.provider)}</b>{" "}
                    <small>{plural(p.sessions, "session")}</small>
                  </span>
                  <b className="provider-amount">
                    {p.total > 0 && p.unpriced >= p.total
                      ? costMode
                        ? "Unpriced"
                        : formatTokens(p.total)
                      : amount(p.total, p.cost)}
                  </b>
                  <small className="provider-detail">
                    {providerDetail(p, costMode, totalCost)}
                  </small>
                </div>
              ))}
            </section>
            <section className="usage-card">
              <h2>
                {range === "24h" ? "Hourly" : "Daily"}{" "}
                {costMode ? "cost" : "processed tokens"}
              </h2>
              <div className="chart-shell">
                <div className="chart-axis">
                  {[4, 3, 2, 1, 0].map((n) => (
                    <span key={n}>
                      {costMode
                        ? formatCost((ceiling * n) / 4)
                        : formatTokens((ceiling * n) / 4)}
                    </span>
                  ))}
                </div>
                <div
                  className="chart-main"
                  tabIndex={0}
                  role="group"
                  aria-label="Usage chart; use left and right arrows to inspect buckets"
                  onFocus={() => setChartActive(true)}
                  onBlur={(e) => {
                    if (
                      !e.currentTarget.contains(e.relatedTarget as Node | null)
                    )
                      setChartActive(false);
                  }}
                  onMouseEnter={() => setChartActive(true)}
                  onMouseLeave={() => setChartActive(false)}
                  onKeyDown={(e) => {
                    if (e.key === "ArrowRight") {
                      e.preventDefault();
                      setHover(Math.min(data.buckets.length - 1, hover + 1));
                    }
                    if (e.key === "ArrowLeft") {
                      e.preventDefault();
                      setHover(Math.max(0, hover - 1));
                    }
                  }}
                  onMouseMove={(e) => {
                    const ratio =
                      (e.nativeEvent.offsetX / e.currentTarget.clientWidth -
                        0.08) /
                      0.88;
                    setHover(
                      Math.max(
                        0,
                        Math.min(
                          data.buckets.length - 1,
                          Math.round(
                            ratio * Math.max(1, data.buckets.length - 1),
                          ),
                        ),
                      ),
                    );
                  }}
                >
                  <svg
                    viewBox="0 0 100 100"
                    preserveAspectRatio="none"
                    aria-hidden="true"
                  >
                    {[8, 29, 50, 71, 92].map((gy, i) => (
                      <g key={gy}>
                        <line
                          x1="8"
                          x2="96"
                          y1={gy}
                          y2={gy}
                          className="chart-grid"
                        />
                        <text x="1" y={gy + 1} className="chart-tick">
                          {costMode
                            ? formatCost((ceiling * (4 - i)) / 4)
                            : formatTokens((ceiling * (4 - i)) / 4)}
                        </text>
                      </g>
                    ))}
                    {chartPaths.map((line) => (
                      <g key={line.name}>
                        <path
                          d={`${line.path} L 96,92 L 8,92 Z`}
                          fill={COLORS[line.name]}
                          opacity=".12"
                        />
                        <path
                          d={line.path}
                          fill="none"
                          stroke={COLORS[line.name]}
                          strokeWidth="2"
                          vectorEffect="non-scaling-stroke"
                        />
                      </g>
                    ))}
                    {chartActive && data.buckets[hover] && (
                      <line
                        x1={x(hover)}
                        x2={x(hover)}
                        y1="8"
                        y2="92"
                        className="chart-crosshair"
                      />
                    )}
                  </svg>
                  {data.buckets.map((b, i) => (
                    <button
                      key={b.start}
                      className="chart-hit"
                      style={{ left: `${x(i)}%` }}
                      aria-label={`${bucketLabel(b.start)}: ${series.map((line) => `${providerName(line.name)} ${costMode ? formatCost(line.values[i]) : formatTokens(line.values[i])}`).join(", ")}`}
                      onFocus={() => setHover(i)}
                      onMouseEnter={() => setHover(i)}
                    />
                  ))}
                  {chartActive && (
                    <div className="chart-tip" aria-live="polite">
                      {data.buckets[hover] && (
                        <>
                          <b>{bucketLabel(data.buckets[hover].start)}</b>
                          {series.map((line) => (
                            <span key={line.name}>
                              <i style={{ background: COLORS[line.name] }} />
                              {providerName(line.name)}{" "}
                              {costMode
                                ? formatCost(line.values[hover])
                                : formatTokens(line.values[hover])}
                            </span>
                          ))}
                        </>
                      )}
                    </div>
                  )}
                </div>
                <div className="chart-xlabels">
                  {[
                    0,
                    Math.floor((data.buckets.length - 1) / 2),
                    data.buckets.length - 1,
                  ].map((i) => (
                    <span key={i}>
                      {data.buckets[i]
                        ? bucketLabel(data.buckets[i].start).toUpperCase()
                        : ""}
                    </span>
                  ))}
                </div>
                <div className="chart-legend">
                  {series.map((line) => (
                    <span key={line.name}>
                      <i style={{ background: COLORS[line.name] }} />
                      {providerName(line.name)}
                    </span>
                  ))}
                </div>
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
            <h2>Tokens by type</h2>
            <div
              className="token-stack"
              role="img"
              aria-label={tokenTypes
                .map(([label, value]) => `${label}: ${formatTokens(value)}`)
                .join(", ")}
            >
              {tokenTypes.map(([label, value], i) => (
                <span
                  key={label}
                  title={`${label}: ${formatTokens(value)}`}
                  style={{
                    width: `${tokenSum ? (value / tokenSum) * 100 : 0}%`,
                    background: `var(--usage-step-${i + 1})`,
                  }}
                />
              ))}
            </div>
            <div className="token-legend">
              {tokenTypes.map(([label, value], i) => (
                <span key={label}>
                  <i style={{ background: `var(--usage-step-${i + 1})` }} />
                  <small>{label}</small>
                  <b>{formatTokens(value)}</b>
                </span>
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
            <table className="ui-table usage-table">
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
                {table === "model"
                  ? data.models.map((m, i) => (
                      <tr key={m.provider + m.model}>
                        <td>{i + 1}</td>
                        <td className="model-cell">
                          <span className="model-name">
                            <ProviderIcon id={m.provider} /> {m.model}
                          </span>
                          <i
                            className="model-bar"
                            style={{
                              width: `${topShare ? (m.share / topShare) * 50 : 0}%`,
                              background: COLORS[m.provider],
                            }}
                          />
                        </td>
                        <td>
                          {m.cost === null ? "Unpriced" : formatCost(m.cost)}
                        </td>
                        <td>{formatShare(m.share)}</td>
                        <td>{formatTokens(m.total)}</td>
                      </tr>
                    ))
                  : data.buckets
                      .slice()
                      .reverse()
                      .map((b) => (
                        <tr key={b.start}>
                          <td>{bucketLabel(b.start)}</td>
                          <td>
                            {Object.values(b.providers).reduce(
                              (n, c) => n + (c?.sessions ?? 0),
                              0,
                            )}
                          </td>
                          <td>{dayCost(Object.values(b.providers))}</td>
                          <td>
                            {formatTokens(
                              Object.values(b.providers).reduce(
                                (n, c) => n + (c?.total ?? 0),
                                0,
                              ),
                            )}
                          </td>
                        </tr>
                      ))}
              </tbody>
            </table>
          </section>
        </>
      )}
      {metric !== "limits" && view.limits.length > 0 && (
        <div className="usage-limit-summary">
          {view.limits.map((l) => (
            <span key={l.provider + l.window_minutes}>
              {providerName(l.provider)} {windowName(l.window_minutes)}{" "}
              <strong>{Math.round(l.used_percent)}%</strong>
            </span>
          ))}
        </div>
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
              Antigravity logs
              <Toggle
                label="Antigravity logs"
                checked={view.settings.antigravity}
                onChange={(v) => change({ antigravity: v })}
              />
            </label>
            <label>
              OpenCode logs
              <Toggle
                label="OpenCode logs"
                checked={view.settings.opencode}
                onChange={(v) => change({ opencode: v })}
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
      {metric !== "limits" && (
        <small className="usage-note">
          Based on local Claude Code, Codex, Antigravity and OpenCode logs.
          Costs use API list prices and may differ from your subscription bill.
        </small>
      )}
    </div>
  );
}

function dayCost(
  cells: ({ cost: number; total: number; unpriced: number } | undefined)[],
) {
  let cost = 0,
    total = 0,
    unpriced = 0;
  for (const c of cells) {
    cost += c?.cost ?? 0;
    total += c?.total ?? 0;
    unpriced += c?.unpriced ?? 0;
  }
  return total > 0 && unpriced >= total ? "Unpriced" : formatCost(cost);
}

function plural(n: number, word: string): string {
  return `${n} ${word}${n === 1 ? "" : "s"}`;
}

function niceCeiling(value: number): number {
  if (value <= 0) return 1;
  const power = 10 ** Math.floor(Math.log10(value));
  const scaled = value / power;
  return (scaled <= 1 ? 1 : scaled <= 2 ? 2 : scaled <= 5 ? 5 : 10) * power;
}
function monotonePath(points: readonly (readonly [number, number])[]): string {
  if (!points.length) return "";
  if (points.length === 1) return `M ${points[0][0]},${points[0][1]}`;
  const slopes = points
    .slice(0, -1)
    .map((p, i) => (points[i + 1][1] - p[1]) / (points[i + 1][0] - p[0]));
  let d = `M ${points[0][0]},${points[0][1]}`;
  for (let i = 0; i < slopes.length; i++) {
    const p = points[i],
      q = points[i + 1],
      m = slopes[i],
      before = slopes[i - 1] ?? m,
      after = slopes[i + 1] ?? m;
    const tangent = (a: number, b: number) =>
      a * b <= 0 ? 0 : (2 * a * b) / (a + b);
    const c1 = tangent(before, m),
      c2 = tangent(m, after);
    d += ` C ${p[0] + (q[0] - p[0]) / 3},${p[1] + (c1 * (q[0] - p[0])) / 3} ${q[0] - (q[0] - p[0]) / 3},${q[1] - (c2 * (q[0] - p[0])) / 3} ${q[0]},${q[1]}`;
  }
  return d;
}
