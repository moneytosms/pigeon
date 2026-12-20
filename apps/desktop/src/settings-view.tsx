import {WorkspacePreferences, type usePreferences} from "./workspace-preferences.tsx";
import { useEffect, useState } from "react";
import {
  Bell,
  Check,
  Copy,
  ChevronDown,
  LoaderCircle,
  RefreshCw,
  Settings2,
} from "lucide-react";
import { Page } from "./page.tsx";
import { useProviders } from "./agent-view.tsx";
import { ProviderIcon, providerName } from "./provider-icon.tsx";
import type { API, Presence, Provider } from "./view-api.ts";
import type { NotifySettings } from "./notify.ts";
import { initials } from "./view-api.ts";
import {
  Button,
  IconButton,
  Loading,
  TextInput,
  Toggle,
  Select,
} from "./ui/components.tsx";
import "./settings.css";

type Section = "Profile" | "Notifications" | "Providers" | "Workspace";

const sections: Section[] = ["Profile", "Notifications", "Providers", "Workspace"];

export function Settings({
  preferences, native,
  api,
  input,
  changeName,
  saveName,
  busy,
  notify,
  changeNotify,
  presence,
  changePresence,
  permission,
  allowSystem,
  section = "Profile",
}: {
  preferences: ReturnType<typeof usePreferences>;
  native:boolean;
  api: API;
  input: string;
  changeName: (name: string) => void;
  saveName: () => void;
  busy: boolean;
  notify?: NotifySettings;
  changeNotify: (change: Record<string, string | boolean>) => void;
  presence?: Presence;
  changePresence: (change: Partial<Presence>) => void;
  permission: NotificationPermission | "unsupported";
  allowSystem: () => void;
  section?: Section;
}) {
  const [view, pick] = useState<Section>(section);
  const [status, setStatus] = useState("");
  useEffect(() => { if (presence) setStatus(presence.status); }, [presence?.status]);
  return (
    <Page
      title="Settings"
      icon={<Settings2 />}
      views={sections}
      view={view}
      pick={(name) => pick(name as Section)}
    >
      <div className="settings-page">
        {view==="Workspace" && <WorkspacePreferences {...preferences} native={native}/>}
        {view === "Profile" && (
          <section>
            <h2>Profile</h2>
            <form
              onSubmit={(e) => {
                e.preventDefault();
                saveName();
              }}
            >
              <label htmlFor="profile-name">Display name</label>
              <div className="profile-row">
                <span className="badge" aria-hidden="true">
                  {initials(input) || "?"}
                </span>
                <TextInput
                  id="profile-name"
                  autoComplete="off"
                  required
                  maxLength={32}
                  value={input}
                  onChange={(e) => changeName(e.target.value)}
                  placeholder="Your name"
                />
                <Button variant="primary" disabled={busy || !input.trim()}>
                  Save
                </Button>
              </div>
            </form>
            {presence && <>
              <form onSubmit={(e) => { e.preventDefault(); changePresence({ status }); }}>
                <label htmlFor="profile-status">Status</label>
                <div className="profile-row">
                  <TextInput id="profile-status" value={status} maxLength={160} onChange={(e) => setStatus(e.target.value)} placeholder="Add a status" />
                  <Button variant="primary" disabled={busy || status === presence.status}>Save</Button>
                </div>
              </form>
              <label>Availability</label>
              <Select label="Availability" value={presence.mode} options={[
                { value: "available", label: "Available" },
                { value: "dnd", label: "Do not disturb" },
                { value: "auto", label: "Auto" },
              ]} onChange={(mode) => changePresence({ mode: mode as Presence["mode"] })} />
              <small>Do not disturb holds requests and silences notifications. Auto silences notifications while allowing your existing automatic reply rules.</small>
            </>}
          </section>
        )}
        {view === "Notifications" && notify && (
          <section>
            <h2>Notifications</h2>
            <fieldset className="notify-settings">
              <div className="notify-toggle">
                <span>Notify me about mentions and requests for my pigeon</span>
                <Toggle
                  label="Notify me about mentions and requests for my pigeon"
                  checked={notify.enabled}
                  onChange={(enabled) => {
                    if (!busy) {
                      changeNotify({ enabled });
                      if (enabled && permission === "default") allowSystem();
                    }
                  }}
                />
              </div>
              <div className="notify-toggle">
                <span>Show message text in notifications</span>
                <Toggle
                  label="Show message text in notifications"
                  checked={notify.preview}
                  onChange={(preview) => {
                    if (!busy && notify.enabled) changeNotify({ preview });
                  }}
                />
              </div>
              <div className="notify-toggle">
                <span>Alert me when an agent needs you</span>
                <Toggle
                  label="Alert me when an agent needs you"
                  checked={notify.agents !== false}
                  onChange={(agents) => {
                    if (!busy && notify.enabled) changeNotify({ agents });
                  }}
                />
              </div>
              <div className="notify-toggle">
                <span>Play a sound with agent alerts</span>
                <Toggle
                  label="Play a sound with agent alerts"
                  checked={!!notify.sound}
                  onChange={(sound) => {
                    if (!busy && notify.enabled && notify.agents !== false)
                      changeNotify({ sound });
                  }}
                />
              </div>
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
                <Button onClick={allowSystem} icon={<Bell />}>
                  Allow system notifications
                </Button>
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
        <span>{providers.length} more providers not installed</span>
        <span className="provider-stack">
          {providers.slice(0, 6).map((p) => (
            <ProviderIcon key={p.id} id={p.id} size={16} />
          ))}
        </span>
        <ChevronDown size={16} className={open ? "rotated" : ""} />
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
  const checking = provider.installed && provider.signed_in == null;
  const needsSignIn =
    provider.installed && provider.signed_in === false && !!provider.sign_in;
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
        <span className={`provider-status ${statusClass(provider)}`}>
          {checking && <LoaderCircle size={13} className="spin" />}
          <i />
          {readiness(provider)}
        </span>
      </div>
      {provider.approval_only && provider.signed_in === true ? (
        <small className="provider-note">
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
function statusClass(p: Provider) {
  return p.signed_in === false
    ? "warning"
    : p.signed_in === true && !p.approval_only
      ? "ready"
      : "muted";
}
