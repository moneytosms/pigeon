import { useState } from "react";
import { Bell, ChevronRight, Settings2 } from "lucide-react";
import { Page } from "./page.tsx";
import type { API } from "./view-api.ts";
import type { NotifySettings } from "./notify.ts";
import { initials } from "./view-api.ts";

type Section = "Profile" | "Notifications" | "Providers";

const sections: Section[] = ["Profile", "Notifications", "Providers"];

export function Settings({
  api,
  input,
  changeName,
  saveName,
  busy,
  notify,
  changeNotify,
  permission,
  allowSystem,
  section = "Profile",
}: {
  api: API;
  input: string;
  changeName: (name: string) => void;
  saveName: () => void;
  busy: boolean;
  notify?: NotifySettings;
  changeNotify: (change: Record<string, string | boolean>) => void;
  permission: NotificationPermission | "unsupported";
  allowSystem: () => void;
  section?: Section;
}) {
  const [view, pick] = useState<Section>(section);
  void api;
  return (
    <Page
      title="Settings"
      icon={<Settings2 />}
      views={sections}
      view={view}
      pick={(name) => pick(name as Section)}
    >
      <div className="settings-page">
        {view === "Profile" && (
          <section>
            <h2>Profile</h2>
            <form
              onSubmit={(e) => {
                e.preventDefault();
                saveName();
              }}
            >
              <label>
                Display name
                <input
                  autoComplete="off"
                  required
                  maxLength={32}
                  value={input}
                  onChange={(e) => changeName(e.target.value)}
                  placeholder="Your name"
                />
              </label>
              <div className="row spread">
                <span className="badge">{initials(input) || "?"}</span>
                <button className="primary" disabled={busy || !input.trim()}>
                  Save <ChevronRight />
                </button>
              </div>
            </form>
          </section>
        )}
        {view === "Notifications" && notify && (
          <section>
            <h2>Notifications</h2>
            <fieldset className="notify-settings">
              <label className="tick">
                <input
                  type="checkbox"
                  checked={notify.enabled}
                  disabled={busy}
                  onChange={(e) => {
                    changeNotify({ enabled: e.target.checked });
                    if (e.target.checked && permission === "default")
                      allowSystem();
                  }}
                />
                Notify me about mentions and requests for my pigeon
              </label>
              <label className="tick">
                <input
                  type="checkbox"
                  checked={notify.preview}
                  disabled={busy || !notify.enabled}
                  onChange={(e) => changeNotify({ preview: e.target.checked })}
                />
                Show message text in notifications
              </label>
              <small>
                {permission === "granted"
                  ? "Shown as system notifications."
                  : permission === "unsupported"
                    ? "This window can’t show system notifications, so Pigeon shows them here instead."
                    : permission === "denied"
                      ? "System notifications are blocked for Pigeon, so they appear in this window instead."
                      : "Pigeon shows them in this window until you allow system notifications."}
              </small>
              {permission === "default" && notify.enabled && (
                <button onClick={allowSystem}>
                  <Bell />
                  Allow system notifications
                </button>
              )}
            </fieldset>
          </section>
        )}
      </div>
    </Page>
  );
}
