import { ConsultReview } from "./consult-review.tsx";
import { useState } from "react";
import { ChevronDown, PauseCircle } from "lucide-react";
import "./provider-guide.css";

// Static guidance only, not an adapter selection or owner approval. No room,
// account, executable, custom arguments or chat data enters this component.
const guides = [
  {
    name: "Codex",
    status: "codex login status",
    login: "codex login",
    reason: "Pigeon cannot yet verify that a Codex session stays inside its allowed workspace.",
  },
  {
    name: "Claude Code",
    status: "claude auth status --text",
    login: "claude auth login",
    reason: "Signing in to Claude Code does not authorize Pigeon to use your subscription.",
  },
  {
    name: "Antigravity",
    status: "agy login --status",
    login: "agy login",
    reason: "Use Antigravity CLI 1.5.28 or later for this status command. Login does not verify tool isolation.",
  },
  {
    name: "OpenCode",
    status: "opencode auth list",
    login: null,
    reason: "This only lists saved accounts. It cannot confirm an active login. Manage accounts in OpenCode.",
  },
  {
    name: "Other ACP",
    login: null,
    status: null,
    reason: "Custom ACP tools have no verified adapter here.",
  },
] as const;

export function ProviderGuide() {
  const [index, choose] = useState(0);
  const guide = guides[index];
  return (
    <section className="provider-guide" aria-labelledby="provider-title">
      <h3 id="provider-title">My pigeon</h3>
      <strong>
        <PauseCircle aria-hidden /> Paused · No provider connected
      </strong>
      <p>Chat works without setup. Mentions never start an agent in this preview.</p>
      <small>Reload to clear demo rooms, messages and settings.</small>
      <details>
        <summary><ChevronDown aria-hidden /> Provider setup guide</summary>
        <div className="provider-choices" role="group" aria-label="Show instructions for">
          {guides.map(({ name }, i) => (
            <button key={name} type="button" aria-pressed={index === i} onClick={() => choose(i)}>
              {name}
            </button>
          ))}
        </div>
        <div role="status" aria-atomic="true">
          {guide.status ? (
            <>
              <p>Already use {guide.name}? Check in your own terminal:</p>
              <code>{guide.status}</code>
              {guide.login && <p>Need to sign in? Run <strong>{guide.login}</strong> in your own terminal.</p>}
              <small>Keep the output private. Pigeon does not need it.</small>
            </>
          ) : (
            <p>Use your agent separately. Pigeon cannot import a session from T3 Code or Orca.</p>
          )}
          <p><strong>Unavailable here.</strong> {guide.reason}</p>
        </div>
        <small>No device scan, sign-in or access to conversations. Closing Settings resets this guide.</small>
        {guide.login && (
          <small>
            Using the source checkout? The optional provider-status check runs
            in your terminal on macOS or Linux. Login alone never enables replies.
          </small>
        )}
      </details>
      <ConsultReview />
    </section>
  );
}
