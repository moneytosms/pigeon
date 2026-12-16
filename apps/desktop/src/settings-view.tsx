import { useEffect, useState } from "react";
import { Bell, Check, ChevronRight, Copy, RefreshCw, Settings2 } from "lucide-react";
import { Page } from "./page.tsx";
import { useProviders } from "./agent-view.tsx";
import { ProviderIcon, providerName } from "./provider-icon.tsx";
import type { API, Provider } from "./view-api.ts";
import type { NotifySettings } from "./notify.ts";
import { initials } from "./view-api.ts";
import "./settings.css";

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
        {view === "Providers" && <Providers api={api} />}
      </div>
    </Page>
  );
}

function Providers({ api }: { api: API }) {
  const { all, problem, refresh } = useProviders(api);
  return (
    <section>
      <div className="row spread">
        <h2>Providers</h2>
        <button onClick={refresh}>
          <RefreshCw />
          Refresh
        </button>
      </div>
      {problem ? (
        <p role="alert">
          Couldn’t read provider status. Check that Pigeon is running, then
          refresh.
        </p>
      ) : !all ? (
        <p>Checking installed providers…</p>
      ) : !all.length ? (
        <p>No providers found.</p>
      ) : (
        <ul className="settings-providers">
          {all.map((p) => (
            <ProviderRow key={p.id} provider={p} />
          ))}
        </ul>
      )}
    </section>
  );
}

function ProviderRow({ provider }: { provider: Provider }) {
  const [copied, setCopied] = useState(false);
  const [failed, setFailed] = useState(false);
  const needsSignIn =
    provider.installed && provider.signed_in !== true && !!provider.sign_in;
  useEffect(() => {
    if (!copied) return;
    const timer = setTimeout(() => setCopied(false), 2000);
    return () => clearTimeout(timer);
  }, [copied]);
  async function copy() {
    try {
      await navigator.clipboard.writeText(provider.sign_in);
      setFailed(false);
      setCopied(true);
    } catch {
      setCopied(false);
      setFailed(true);
    }
  }
  return (
    <li className="settings-provider">
      <div className="row spread">
        <span className="row">
          <ProviderIcon id={provider.id} />
          {providerName(provider.id)}
          {provider.version && <small>{provider.version}</small>}
        </span>
        <small>{readiness(provider)}</small>
      </div>
      {!provider.installed && (
        <small>Not installed on this computer.</small>
      )}
      {needsSignIn && (
        <div className="settings-signin">
          <code>{provider.sign_in}</code>
          <button onClick={copy}>
            {copied ? <Check /> : <Copy />}
            {copied ? "Copied" : "Copy"}
          </button>
          <small>Run this in a terminal, then press Refresh.</small>
          {failed && (
            <small role="alert">
              Couldn’t copy. Select the command and copy it yourself.
            </small>
          )}
        </div>
      )}
    </li>
  );
}

function readiness(p: Provider) {
  if (!p.installed) return "Not installed";
  if (p.signed_in === false) return "Sign in required";
  if (p.signed_in == null) return "Sign-in not verified";
  return p.approval_only ? "Review required" : "Ready";
}
