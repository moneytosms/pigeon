import { useState } from "react";
import { Bird, RefreshCw } from "lucide-react";
import { Agents } from "./agent-view.tsx";
import { Page } from "./page.tsx";
import type { API } from "./view-api.ts";
import { AgentWatch } from "./watch-view.tsx";
import "./agents.css";

export function AgentsPage({
  api,
  openSettings,
}: {
  api: API;
  openSettings: () => void;
}) {
  const [view, pick] = useState("Live");
  const [refreshKey, refresh] = useState(0);
  return (
    <Page
      title="Agents"
      icon={<Bird />}
      views={["Live", "List", "Timeline", "Ask"]}
      view={view}
      pick={pick}
      actions={
        <button
          aria-label="Refresh agents"
          onClick={() => refresh((n) => n + 1)}
        >
          <RefreshCw />
        </button>
      }
    >
      {view === "Ask" ? (
        <Agents api={api} openSettings={openSettings} />
      ) : (
        <AgentWatch
          key={refreshKey}
          api={api}
          view={
            view === "List" ? "List" : view === "Timeline" ? "Timeline" : "Live"
          }
        />
      )}
    </Page>
  );
}
