import { Bird } from "lucide-react";
import { Agents } from "./agent-view.tsx";
import { Page } from "./page.tsx";
import type { API } from "./view-api.ts";
import { AgentWatch } from "./watch-view.tsx";

export function AgentsPage({ api }: { api: API; openSettings: () => void }) {
  return (
    <Page title="Agents" icon={<Bird />}>
      <div className="agents-home">
        <AgentWatch api={api} />
        <Agents api={api} />
      </div>
    </Page>
  );
}
