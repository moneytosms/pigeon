import { useState } from "react";
import { Bird } from "lucide-react";
import { Agents } from "./agent-view.tsx";
import { Page, PageEmpty } from "./page.tsx";
import type { API } from "./view-api.ts";
import { AgentWatch } from "./watch-view.tsx";
import { useProviders } from "./agent-view.tsx";
import "./agents.css";

export function AgentsPage({ api, openSettings }: { api: API; openSettings: () => void }) {
  const [view, pick] = useState("Live");
  const providers = useProviders(api);
  return (
    <Page title="Agents" icon={<Bird />} views={["Live", "Timeline", "Ask"]} view={view} pick={pick}>
      {view === "Ask" ? <Agents api={api} /> : !providers.all ? <p className="agents-loading">Loading agents…</p> : !providers.all.some((p) => p.installed && p.signed_in !== false) ? <PageEmpty> Add a provider to start viewing your agents.<button onClick={openSettings}>Open Settings</button></PageEmpty> : <AgentWatch api={api} view={view === "Live" ? "Live" : "Timeline"} />}
    </Page>
  );
}
