import { useEffect, useState } from "react";
import {
  Bell,
  Check,
  ChevronRight,
  Copy,
  RefreshCw,
  Settings2,
} from "lucide-react";
import { Page } from "./page.tsx";
import { useProviders } from "./agent-view.tsx";
import { ProviderIcon, providerName } from "./provider-icon.tsx";
import type { API, Provider } from "./view-api.ts";
import type { NotifySettings } from "./notify.ts";
import { initials } from "./view-api.ts";
import { Button, IconButton, Loading } from "./ui/components.tsx";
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
        <Button onClick={refresh}>
          <RefreshCw />
          Refresh
        </Button>
      </div>
      {problem ? (
        <p role="alert">
          Couldn’t read provider status. Check that Pigeon is running, then
          refresh.
        </p>
      ) : !all ? (
        <Loading label="Checking providers" />
      ) : !all.length ? (
        <p>No providers found.</p>
      ) : (
        <>
          <h3>Set up</h3>
          <ul className="settings-providers">
            {all
              .filter((p) => p.installed)
              .map((p) => (
                <ProviderRow key={p.id} provider={p} />
              ))}
          </ul>
          <NotInstalled providers={all.filter((p) => !p.installed)} />
        </>
      )}
    </section>
  );
}

function NotInstalled({ providers }: { providers: Provider[] }) {
  const [open, setOpen] = useState(false);
  return (
    <div>
      <button
        className="provider-disclosure"
        aria-expanded={open}
        onClick={() => setOpen(!open)}
      >
        {providers.length} more providers not installed
      </button>
      {open && (
        <div className="provider-chips">
          {providers.map((p) => (
            <span key={p.id} title={p.sign_in || providerName(p.id)}>
              <ProviderIcon id={p.id} size={16} />
              {providerName(p.id)}
            </span>
          ))}
        </div>
      )}
    </div>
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
          <ProviderIcon id={provider.id} size={24} />
          {providerName(provider.id)}
          {provider.version && <small>{provider.version}</small>}
        </span>
        <span className="provider-status">{readiness(provider)}</span>
      </div>
      {provider.approval_only ? (
        <small>
          Pigeon drafts answers with {providerName(provider.id)}; you approve
          each one in Requests before it is sent.
        </small>
      ) : null}
      {needsSignIn && (
        <div className="settings-signin">
          <code>{provider.sign_in}</code>
          <IconButton
            aria-label="Copy sign-in command"
            title={copied ? "Copied" : "Copy command"}
            onClick={copy}
            icon={copied ? <Check /> : <Copy />}
          />
          <small>Run in a terminal, then Refresh</small>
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
  if (p.signed_in === false) return "Sign in needed";
  if (p.signed_in == null) return "Checking";
  return p.approval_only ? "You review answers" : "Ready";
}
