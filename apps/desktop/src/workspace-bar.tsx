import { useEffect, useState } from "react";
import { Gauge, Inbox, PanelLeft, SquareTerminal } from "lucide-react";
import { offsetNow, windowName, type UsageView } from "./usage-model.ts";
import { providerName } from "./provider-icon.tsx";
import type { API, Presence } from "./view-api.ts";

export function WorkspaceBar({
  api,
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
  presence?: Presence;
  openProfile: () => void;
  sidebar: boolean;
  toggleSidebar: () => void;
  terminal: boolean;
  toggleTerminal?: () => void;
  requests: number;
  openRequests: () => void;
  openUsage: () => void;
}) {
  const [limits, setLimits] = useState<
    Extract<UsageView, { enabled: true }>["limits"]
  >([]);
  useEffect(() => {
    let disposed = false;
    let pending = false;
    async function update() {
      if (document.hidden || pending) return;
      pending = true;
      try {
        const view = await api<UsageView>({ op: "usage", offset: offsetNow() });
        if (!disposed) setLimits(view.enabled ? view.limits : []);
      } catch {
        if (!disposed) setLimits([]);
      } finally {
        pending = false;
      }
    }
    void update();
    const timer = window.setInterval(update, 60000);
    document.addEventListener("visibilitychange", update);
    window.addEventListener("usage-change", update);
    return () => {
      disposed = true;
      clearInterval(timer);
      document.removeEventListener("visibilitychange", update);
      window.removeEventListener("usage-change", update);
    };
  }, [api]);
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
        <button
          aria-label="Toggle terminal"
          aria-pressed={terminal}
          title="Toggle terminal (Ctrl+`)"
          onClick={toggleTerminal}
        >
          <SquareTerminal />
        </button>
      )}
      {presence && (
        <button
          onClick={openProfile}
          title={presence.status || "Set your status"}
        >
          {presence.mode === "dnd"
            ? "Do not disturb"
            : presence.mode === "auto"
              ? "Auto"
              : "Available"}
        </button>
      )}
      <button onClick={openRequests}>
        <Inbox />
        Requests · {requests}
      </button>
      <button className="bar-usage" onClick={openUsage} aria-label="Open Usage">
        <Gauge />
        {limits.length === 0
          ? "Usage"
          : limits.map((l) => (
              <span
                key={l.provider + l.window_minutes}
                title={
                  "Resets " + new Date(l.resets_at * 1000).toLocaleString()
                }
              >
                {providerName(l.provider)} {windowName(l.window_minutes)}{" "}
                <b>{Math.round(l.used_percent)}% used</b>
              </span>
            ))}
      </button>
    </div>
  );
}
