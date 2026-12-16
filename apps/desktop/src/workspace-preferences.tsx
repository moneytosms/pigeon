import { useEffect, useState } from "react";
import "./appearance.css";
import { Select, Toggle } from "./ui/components.tsx";
import { ProviderIcon, providerName } from "./provider-icon.tsx";
import { PROVIDERS } from "./usage-model.ts";

const mac = navigator.platform.startsWith("Mac");
export const terminals = [
  ...(mac
    ? [
        { value: "ghostty", label: "Ghostty" },
        { value: "terminal", label: "Terminal.app" },
        { value: "iterm", label: "iTerm2" },
      ]
    : []),
  { value: "embedded", label: "Embedded terminal" },
  ...(!mac ? [{ value: "system", label: "System terminal" }] : []),
];
const items = {
  agents: "Running agents",
  requests: "Requests",
  presence: "Availability",
  tokens: "Today’s token total",
  emoji: "Emoji accents",
};
const defaults = {
  agents: true,
  requests: true,
  presence: true,
  tokens: true,
  emoji: true,
  claude: true,
  codex: true,
  opencode: true,
  antigravity: true,
  terminal: terminals[0].value,
  appearance: "dark",
  textSize: "medium",
  density: "comfortable",
};
export type Preferences = typeof defaults;
const key = "workspace-preferences";
export function usePreferences() {
  const [prefs, set] = useState(() => {
    try {
      return {
        ...defaults,
        ...JSON.parse(localStorage.getItem(key) ?? "{}"),
      } as Preferences;
    } catch {
      return defaults;
    }
  });
  useEffect(() => {
    const root = document.documentElement;
    const scheme = window.matchMedia("(prefers-color-scheme: light)");
    const apply = () => {
      root.dataset.appearance =
        prefs.appearance === "system"
          ? scheme.matches
            ? "light"
            : "dark"
          : prefs.appearance;
      root.dataset.textSize = prefs.textSize;
      root.dataset.density = prefs.density;
    };
    apply();
    scheme.addEventListener("change", apply);
    return () => {
      scheme.removeEventListener("change", apply);
      delete root.dataset.appearance;
      delete root.dataset.textSize;
      delete root.dataset.density;
    };
  }, [prefs.appearance, prefs.textSize, prefs.density]);
  function update(change: Partial<Preferences>) {
    const next = { ...prefs, ...change };
    localStorage.setItem(key, JSON.stringify(next));
    set(next);
  }
  return { prefs, update };
}
export function WorkspacePreferences({
  prefs,
  update,
  native,
}: {
  prefs: Preferences;
  update: (change: Partial<Preferences>) => void;
  native: boolean;
}) {
  return (
    <>
      <section>
        <h2>Appearance</h2>
        <div className="notify-toggle">
          <span>Theme</span>
          <Select
            label="Theme"
            value={prefs.appearance}
            options={[
              { value: "dark", label: "Dark" },
              { value: "light", label: "Light" },
              { value: "system", label: "System" },
            ]}
            onChange={(appearance) => update({ appearance })}
          />
        </div>
        <div className="notify-toggle">
          <span>Text size</span>
          <Select
            label="Text size"
            value={prefs.textSize}
            options={[
              { value: "small", label: "Small" },
              { value: "medium", label: "Medium" },
              { value: "large", label: "Large" },
            ]}
            onChange={(textSize) => update({ textSize })}
          />
        </div>
        <div className="notify-toggle">
          <span>Density</span>
          <Select
            label="Density"
            value={prefs.density}
            options={[
              { value: "compact", label: "Compact" },
              { value: "comfortable", label: "Comfortable" },
            ]}
            onChange={(density) => update({ density })}
          />
        </div>
      </section>
      {native && (
        <section>
          <h2>Terminal</h2>
          <div className="notify-toggle">
            <span>Open with Ctrl + backtick</span>
            <Select
              label="Terminal app"
              value={prefs.terminal}
              options={terminals}
              onChange={(terminal) => update({ terminal })}
            />
          </div>
        </section>
      )}
      <section>
        <h2>Status bar</h2>
        {(Object.keys(items) as (keyof typeof items)[]).map((id) => (
          <div className="notify-toggle" key={id}>
            <span>{items[id]}</span>
            <Toggle
              label={items[id]}
              checked={prefs[id]}
              onChange={(v) => update({ [id]: v })}
            />
          </div>
        ))}
      </section>
      <section>
        <h2>Providers in the status bar</h2>
        <small>
          Show limits when available and today’s tokens otherwise. Hiding a
          provider here keeps it in Usage.
        </small>
        {PROVIDERS.map((id) => (
          <div className="notify-toggle" key={id}>
            <span className="preference-provider">
              <ProviderIcon id={id} />
              {providerName(id)}
            </span>
            <Toggle
              label={providerName(id)}
              checked={prefs[id]}
              onChange={(v) => update({ [id]: v })}
            />
          </div>
        ))}
      </section>
    </>
  );
}
