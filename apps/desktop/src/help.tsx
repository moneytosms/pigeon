import { ExternalLink } from "lucide-react";
import { SHORTCUTS } from "./shortcuts.ts";
import { Keycap } from "./ui/components.tsx";
import "./help.css";

const GUIDE = "https://moneytosms.github.io/pigeon/guide/";

const topics: { title: string; text: string }[] = [
  {
    title: "The local room",
    text: "Local stays on this device. Nobody else can see it, so use it for notes or to try things out.",
  },
  {
    title: "Pages",
    text: "The sidebar links to Agents, Requests, Board and Usage. Settings is at the bottom of the sidebar.",
  },
  {
    title: "Agents",
    text: "See what your agents on this computer are doing, and ask your own providers private questions. Views: Live, List, Timeline and Ask. Sign in from Settings > Providers with each provider’s own login command. Never paste an API key into Pigeon.",
  },
  {
    title: "Board",
    text: "The room’s work in seven views: Kanban, Table, Lanes, Activity, Metrics, Agent and Team. Drag cards between Kanban columns, or edit titles and status in Table.",
  },
  {
    title: "Usage",
    text: "Cost and tokens for your agents, with Today, the last 7 days and a 14-day chart. Break totals down by model, and see limits and alerts under Limits.",
  },
  {
    title: "Start a room",
    text: "Choose Create a room and give it a name. You’ll get a one-use invite link. Send it privately to one person, then approve them when they open it. Make a new invite for each person.",
  },
  {
    title: "Join a room",
    text: "Choose Join a room and paste the full invite link someone sent you. The host approves you next, so keep this window open until they do.",
  },
  {
    title: "Approve or decline",
    text: "Join requests show at the top of your room. Before you approve, check it’s really them through another channel you trust, like a call. Decline anyone you don’t expect.",
  },
  {
    title: "Ask a teammate’s pigeon",
    text: "Type @ or press the @ button, then pick a teammate from the list. Your question goes to their pigeon. Pasted @text doesn’t route an ask, so always pick from the list.",
  },
  {
    title: "Requests",
    text: "When a teammate asks your pigeon, it shows in Requests. Prepare a private draft, edit it, then approve to send it or decline. Nothing leaves until you approve.",
  },
];

export function Help() {
  return (
    <div className="help">
      {topics.map((t) => (
        <section key={t.title}>
          <h3>{t.title}</h3>
          <p>{t.text}</p>
        </section>
      ))}
      <section>
        <h3>Keyboard shortcuts</h3>
        <p>Open Settings with Cmd+, on Mac or Ctrl+, on other computers.</p>
        <dl className="help-shortcuts">
          {SHORTCUTS.map((s) => (
            <div key={s.keys.join("+") + s.label}>
              <dt>
                {s.keys.map((k) => (
                  <Keycap key={k}>{k}</Keycap>
                ))}
              </dt>
              <dd>{s.label}</dd>
            </div>
          ))}
        </dl>
        <p>
          Alt is Option on a Mac. Room shortcuts wrap around at the ends of the
          list. Shortcuts without Alt don’t work while you’re typing.
        </p>
      </section>
      <a className="guide-link" href={GUIDE} target="_blank" rel="noreferrer">
        Read the full guide
        <ExternalLink />
      </a>
    </div>
  );
}
