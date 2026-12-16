import { useState } from "react";
import { Select } from "./ui/components.tsx";

const efforts = ["none", "minimal", "low", "medium", "high", "xhigh"];
const summaries = ["auto", "concise", "detailed", "none"];
const verbosity = ["low", "medium", "high"];
export type RoomPigeonProfile = {
  model?: string;
  effort?: string;
  summary?: string;
  verbosity?: string;
};

export function PigeonRoomProfile({
  profile,
  apply,
}: {
  profile: RoomPigeonProfile;
  apply: (value: RoomPigeonProfile) => void;
}) {
  const [form, set] = useState(profile);
  const [notice, say] = useState("");
  const model = form.model?.trim() ?? "";
  const valid =
    !model ||
    (/^[a-z0-9][a-z0-9._-]{0,95}$/.test(model) && !model.includes(".."));
  const update = (key: keyof RoomPigeonProfile, value: string) => {
    set((previous) => ({ ...previous, [key]: value }));
    say("");
  };
  function save() {
    if (!valid) return;
    const next = Object.fromEntries(
      Object.entries({ ...form, model }).filter(([, value]) => value),
    );
    apply(next);
    say("Saved for this room. Applies to the next Codex draft.");
  }
  function select(
    key: "effort" | "summary" | "verbosity",
    label: string,
    options: string[],
  ) {
    return (
      <label>
        {label}
        <Select
          label={label}
          value={form[key] ?? ""}
          options={[
            { value: "", label: "Use companion default" },
            ...options.map((option) => ({ value: option, label: option })),
          ]}
          onChange={(value) => update(key, value)}
        />
      </label>
    );
  }
  return (
    <details className="live-tools pair-intro pigeon-room-profile">
      <summary>Your pigeon in this room</summary>
      <form
        onSubmit={(event) => {
          event.preventDefault();
          save();
        }}
      >
        <small>
          Only on this device. These settings don't change chat permissions or
          background status replies.
        </small>
        <label>
          Codex model
          <input
            aria-label="Codex model"
            value={form.model ?? ""}
            maxLength={96}
            autoComplete="off"
            spellCheck={false}
            placeholder="Use companion default"
            onChange={(event) => update("model", event.currentTarget.value)}
          />
        </label>
        {!valid && (
          <small role="alert">
            Enter the model ID from your provider, not a command or flag.
          </small>
        )}
        {select("effort", "Reasoning effort", efforts)}
        {select("summary", "Reasoning summary", summaries)}
        {select("verbosity", "Reply detail", verbosity)}
        <small>
          Effort requires a model here or an explicit model in your local
          companion defaults. Reasoning summaries aren’t posted to the room.
        </small>
        <div className="pair-buttons">
          <button className="primary" type="submit" disabled={!valid}>
            Apply room settings
          </button>
          <button
            type="button"
            onClick={() => {
              set({});
              apply({});
              say("Restored companion defaults.");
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
