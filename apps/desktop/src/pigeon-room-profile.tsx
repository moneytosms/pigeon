import { useState } from "react";
import { Select } from "./ui/components.tsx";

const defaultPrompt =
  "Answer the teammate’s question directly. Use project evidence, flag uncertainty and keep replies concise.";
const efforts = ["none", "minimal", "low", "medium", "high", "xhigh"];
export type RoomPigeonProfile = {
  prompt?: string;
  model?: string;
  effort?: string;
  summary?: string;
  verbosity?: string;
};

export function PigeonRoomProfile({
  profile,
  modelEffortSupported,
  owner = false,
  apply,
}: {
  profile: RoomPigeonProfile;
  modelEffortSupported: boolean;
  owner?: boolean;
  apply: (value: RoomPigeonProfile) => Promise<void> | void;
}) {
  const defaults = owner ? { prompt: defaultPrompt } : {};
  const [form, set] = useState<RoomPigeonProfile>(() => ({
    ...profile,
    ...(owner && !profile.prompt ? defaults : {}),
  }));
  const [notice, say] = useState("");
  const model = form.model?.trim() ?? "";
  const valid =
    !model ||
    (/^[a-z0-9][a-z0-9._-]{0,95}$/.test(model) && !model.includes(".."));
  const update = (key: keyof RoomPigeonProfile, value: string) => {
    set((previous) => ({ ...previous, [key]: value }));
    say("");
  };
  async function save() {
    if (!valid) return;
    const next = Object.fromEntries(
      Object.entries({ ...form, model }).filter(([, value]) => value),
    );
    try {
      await apply(next);
      say("Saved for this room.");
    } catch {
      say("Couldn’t save these settings.");
    }
  }
  async function saveDefaults() {
    try {
      await apply({});
      set(defaults);
      say("Restored defaults.");
    } catch {
      say("Couldn’t save these settings.");
    }
  }
  return (
    <details className="live-tools pair-intro pigeon-room-profile">
      <summary>
        {owner ? "Prompt and model" : "Your pigeon in this room"}
      </summary>
      <form
        onSubmit={(event) => {
          event.preventDefault();
          save();
        }}
      >
        {owner && (
          <>
            <label>
              System prompt
              <textarea
                value={form.prompt ?? ""}
                maxLength={4000}
                rows={5}
                placeholder={defaultPrompt}
                onChange={(event) =>
                  update("prompt", event.currentTarget.value)
                }
              />
            </label>
            <small>
              Set how your Pigeon answers in this room. Safety rules and
              approval settings always apply. Recent mentions and approved
              answers stay within their channel. Older exchanges are shortened
              locally.
            </small>
          </>
        )}
        {modelEffortSupported ? (
          <>
            <label>
              Codex model
              <input
                aria-label="Codex model"
                value={form.model ?? ""}
                maxLength={96}
                autoComplete="off"
                spellCheck={false}
                placeholder="Provider default"
                onChange={(event) => update("model", event.currentTarget.value)}
              />
            </label>
            {!valid && (
              <small role="alert">Enter a model ID without flags.</small>
            )}
            {(
              [
                ["effort", "Reasoning effort", efforts],
                [
                  "summary",
                  "Reasoning summary",
                  ["auto", "concise", "detailed", "none"],
                ],
                ["verbosity", "Reply detail", ["low", "medium", "high"]],
              ] as const
            ).map(([key, label, choices]) => (
              <label key={key}>
                {label}
                <Select
                  label={label}
                  value={form[key] ?? ""}
                  options={[
                    { value: "", label: "Provider default" },
                    ...choices.map((value) => ({ value, label: value })),
                  ]}
                  onChange={(value) => update(key, value)}
                />
              </label>
            ))}
            <small>
              Choose options supported by your model. Reasoning summaries stay
              out of the room.
            </small>
          </>
        ) : (
          <small>This provider uses its own model and effort settings.</small>
        )}
        <div className="pair-buttons">
          <button className="primary" type="submit" disabled={!valid}>
            Apply room settings
          </button>
          <button
            type="button"
            onClick={() => {
              void saveDefaults();
            }}
          >
            Use defaults
          </button>
        </div>
        {notice && <small role="status">{notice}</small>}
      </form>
    </details>
  );
}
