import { ExternalLink } from "lucide-react";
import { SHORTCUTS } from "./shortcuts.ts";
import { Keycap } from "./ui/components.tsx";
import "./help.css";

const GUIDE = "https://moneytosms.github.io/pigeon/guide/";

type Topic = { title: string; text: string };

const groups: { title: string; topics: Topic[] }[] = [
  {
    title: "Pages",
    topics: [
      {
        title: "Agents",
        text: "See what your agents on this computer are doing in Live, List and Timeline, and ask your own providers private questions in Ask. Sign in from Settings > Providers with each provider’s own login command. Never paste an API key into Pigeon.",
      },
      {
        title: "Requests",
        text: "When a teammate asks your pigeon, it shows here. Prepare a private draft, edit it, then approve to send it or decline. Nothing leaves until you approve.",
      },
      {
        title: "Board",
        text: "The room’s work in Kanban, Table, Lanes, Activity, Metrics, Agent and Team. Drag cards between Kanban columns, or edit titles and status in Table.",
      },
      {
        title: "Usage",
        text: "Cost and tokens from Claude Code, Codex, Antigravity and OpenCode logs on this computer. Costs are estimates at API list prices; models with no published price show as Unpriced. Pick a provider and a range from 24 hours to 90 days, switch between Cost, Tokens and Limits, and break totals down by model or day.",
      },
    ],
  },
  {
    title: "Rooms",
    topics: [
      {
        title: "The local room",
        text: "Local stays on this device. Nobody else can see it, so use it for notes or to try things out.",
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
    ],
  },
];

export function Help() {
  return (
    <div className="help">
      {groups.map((g) => (
        <section key={g.title} className="help-group">
          <h2>{g.title}</h2>
          <div className="help-cards">
            {g.topics.map((t) => (
              <article key={t.title}>
                <h3>{t.title}</h3>
                <p>{t.text}</p>
              </article>
            ))}
          </div>
        </section>
      ))}
      <section className="help-group">
        <h2>Keyboard shortcuts</h2>
        <article className="help-keys">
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
            Alt is Option on a Mac, and ⌘ is Ctrl on other computers. Room
            shortcuts wrap around at the ends of the list. Shortcuts without Alt
            don’t work while you’re typing.
          </p>
        </article>
      </section>
      <a className="guide-link" href={GUIDE} target="_blank" rel="noreferrer">
        Read the full guide
        <ExternalLink />
      </a>
    </div>
  );
}
