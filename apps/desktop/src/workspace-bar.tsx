import { useEffect, useState } from "react";
import {
  Bot,
  ChevronDown,
  RefreshCw,
  Gauge,
  Inbox,
  PanelLeft,
  SquareTerminal,
} from "lucide-react";
import {
  PROVIDERS,
  compact,
  tokenCount,
  offsetNow,
  windowName,
  type UsageView,
} from "./usage-model.ts";
import { Menu } from "./ui/components.tsx";
import { terminals, type Preferences } from "./workspace-preferences.tsx";
import { ProviderIcon, providerName } from "./provider-icon.tsx";
import type { API, Presence } from "./view-api.ts";

export function WorkspaceBar({
  api,
  prefs,
  working,
  openAgents,
  presence,
  openProfile,
  sidebar,
  toggleSidebar,
  terminal,
  toggleTerminal,
  requests,
  openRequests,
  openUsage,
}: {
  api: API;
  prefs: Preferences;
  working?: number;
  openAgents: () => void;
  presence?: Presence;
  openProfile: () => void;
  sidebar: boolean;
  toggleSidebar: () => void;
  terminal: boolean;
  toggleTerminal?: (app?: string) => void;
  requests: number;
  openRequests: () => void;
  openUsage: () => void;
}) {
  const [report, setReport] = useState<UsageView>();
  const [refreshing, setRefreshing] = useState(false);
  useEffect(() => {
    let disposed = false,
      pending = false;
    async function update(event?: Event) {
      const manual = event?.type === "bar-refresh";
      if (document.hidden || pending) return;
      pending = true;
      if (manual) setRefreshing(true);
      try {
        const next = await api<UsageView>({
          op: "usage",
          offset: offsetNow(),
          range: "7d",
          ...(manual ? { refresh: true } : {}),
        });
        if (!disposed) setReport(next);
      } catch {
        if (!disposed) setReport(undefined);
      } finally {
        pending = false;
        if (!disposed) setRefreshing(false);
      }
    }
    void update();
    const timer = window.setInterval(update, 60000);
    document.addEventListener("visibilitychange", update);
    window.addEventListener("usage-change", update);
    window.addEventListener("bar-refresh", update);
    return () => {
      disposed = true;
      clearInterval(timer);
      document.removeEventListener("visibilitychange", update);
      window.removeEventListener("usage-change", update);
      window.removeEventListener("bar-refresh", update);
    };
  }, [api]);
  const usage = report?.enabled ? report : undefined;
  const today = usage?.range?.buckets.at(-1)?.providers;
  const rows = PROVIDERS.filter((id) => prefs[id]).flatMap((id) => {
    const limits = (usage?.limits ?? [])
      .filter(
        (l) =>
          l.provider === id &&
          l.pace !== "reset" &&
          (!l.resets_at || l.resets_at > Date.now() / 1000),
      )
      .sort((a, b) => a.window_minutes - b.window_minutes);
    const short = limits.find((l) => l.window_minutes <= 1440);
    const tokens = today?.[id]?.total;
    if (!short && !tokens && !limits.length) return [];
    const detail = [
      providerName(id),
      ...limits.map(
        (l) =>
          windowName(l.window_minutes) +
          " · " +
          Math.round(l.used_percent) +
          "% used" +
          (l.resets_at
            ? " · resets " + new Date(l.resets_at * 1000).toLocaleString()
            : ""),
      ),
      tokens ? compact(tokens) + " tokens today" : "",
    ]
      .filter(Boolean)
      .join("\n");
    return [{ id, detail, percent: short?.used_percent, tokens }];
  });
  const app = terminals.find((t) => t.value === prefs.terminal);
  const mode =
    presence?.mode === "dnd"
      ? "Do not disturb"
      : presence?.mode === "auto"
        ? "Auto"
        : "Available";
  return (
    <div className="workspace-bar" role="group" aria-label="Workspace controls">
      <button
        className="sidebar-switch"
        title="Toggle sidebar (Alt+B)"
        aria-label="Toggle sidebar"
        aria-expanded={sidebar}
        onClick={toggleSidebar}
      >
        <PanelLeft />
      </button>
      {toggleTerminal && (
        <>
          <button
            aria-label="Open terminal"
            aria-pressed={terminal}
            title={(app?.label ?? "Terminal") + " (Ctrl+`)"}
            onClick={() => toggleTerminal()}
          >
            <SquareTerminal />
          </button>
          <Menu
            trigger={<ChevronDown aria-label="Terminal options" />}
            items={terminals.map((t) => ({
              label: t.label,
              onSelect: () => toggleTerminal(t.value),
            }))}
          />
        </>
      )}
      {presence && prefs.presence && (
        <button
          onClick={openProfile}
          title={presence.status || mode}
          aria-label={mode}
        >
          {prefs.emoji ? (
            <span aria-hidden="true">
              {presence.mode === "dnd"
                ? "🌙"
                : presence.mode === "auto"
                  ? "⚡"
                  : "🟢"}
            </span>
          ) : null}
          <span className={prefs.emoji ? "bar-word" : ""}>{mode}</span>
        </button>
      )}
      {prefs.requests && (
        <button onClick={openRequests} aria-label={"Requests · " + requests}>
          <Inbox />
          <span className="bar-word">Requests</span>
          {requests}
        </button>
      )}
      {prefs.agents && working !== undefined && (
        <button
          onClick={openAgents}
          title="Open Agents"
          aria-label={working + " running agents"}
        >
          {prefs.emoji ? <span aria-hidden="true">🐦</span> : <Bot />}
          {working}
          <span className="bar-word">running</span>
        </button>
      )}
      <button className="bar-usage" onClick={openUsage} aria-label="Open Usage">
        {!usage || (!rows.length && !prefs.tokens) ? (
          <>
            <Gauge />
            Usage
          </>
        ) : (
          <>
            {rows.some((r) => r.percent !== undefined) && (
              <span className="bar-word">Used</span>
            )}
            {rows.map(({ id, detail, percent, tokens }) => (
              <span
                className="bar-provider"
                data-quota={percent !== undefined}
                key={id}
                aria-label={detail}
              >
                <ProviderIcon id={id} size={17} />
                {percent !== undefined ? (
                  <b>{Math.round(percent)}%</b>
                ) : tokens ? (
                  <b>{compact(tokens)} tok</b>
                ) : (
                  ""
                )}
              </span>
            ))}
            {prefs.tokens && (
              <span
                className="bar-total"
                title="All providers, including cached tokens"
              >
                <b>{compact(tokenCount(usage.today?.tokens))}</b> tok
                <span className="bar-word"> today</span>
              </span>
            )}
          </>
        )}
      </button>
      {usage && (
        <button
          aria-label="Refresh usage"
          title="Refresh usage"
          disabled={refreshing}
          onClick={() => window.dispatchEvent(new Event("bar-refresh"))}
        >
          <RefreshCw className={refreshing ? "spin" : ""} />
        </button>
      )}
    </div>
  );
}
