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
    reason: "Pigeon cannot yet verify that a Codex session stays inside its allowed workspace.",
  },
  {
    name: "Claude Code",
    status: "claude auth status --text",
    reason: "Signing in to Claude Code does not authorize Pigeon to use your subscription.",
  },
  {
    name: "Other CLIs",
    status: null,
    reason: "Antigravity, OpenCode and custom tools have no verified adapter here.",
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
              <p>Already use {guide.name}? You can check your login in your own terminal:</p>
              <code>{guide.status}</code>
              <small>Keep the output private. Pigeon does not need it.</small>
            </>
          ) : (
            <p>Use your agent separately. Pigeon cannot import a session from T3 Code or Orca.</p>
          )}
          <p><strong>Unavailable here.</strong> {guide.reason}</p>
        </div>
        <small>No device scan, sign-in or access to conversations. Closing Settings resets this guide.</small>
        {guide.name === "Codex" && (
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
