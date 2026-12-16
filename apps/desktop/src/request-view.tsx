import { useEffect, useState } from "react";
import { Bird, Check, CirclePause, X } from "lucide-react";
import {
  time,
  type API,
  type Inbox,
  type Room,
  type Settings,
  type Autonomy,
} from "./view-api.ts";
import { readiness, useProviders } from "./agent-view.tsx";
import { plainError } from "./capabilities.ts";
import { ProviderIcon, providerName } from "./provider-icon.tsx";
import {
  PigeonRoomProfile,
  type RoomPigeonProfile,
} from "./pigeon-room-profile.tsx";
import {
  Button,
  Checkbox,
  Select,
  TextArea,
  TextInput,
} from "./ui/components.tsx";
import "./request-view.css";
import { RoomProjects } from "./room-projects.tsx";

const statusLabel: Record<string, string> = {
  checking: "Checking",
  running: "Drafting",
  review: "Ready to review",
  publishing: "Sending",
  failed: "Failed",
};

export function RequestReview({
  row,
  room,
  api,
  done,
}: {
  row: Inbox;
  room: Room;
  api: API;
  done: () => void;
}) {
  const [text, edit] = useState(row.answer ?? "");
  const [busy, set] = useState(false);
  const [failed, warn] = useState(false);
  const name =
    room.members.find((m) => m.id === row.asker)?.name ??
    row.asker.slice(0, 10);
  async function decide(decision: "approve" | "prepare" | "decline") {
    set(true);
    warn(false);
    try {
      await api({
        op: "ask_review",
        request_id: row.request_id,
        decision,
        ...(decision === "approve" ? { text } : {}),
      });
      done();
    } catch {
      warn(true);
    } finally {
      set(false);
    }
  }
  return (
    <section className="review request">
      <header className="request-head">
        <Bird aria-hidden="true" />
        <span className="request-who">
          <strong>{name}</strong> asked your pigeon
        </span>
        <span className="request-meta">
          {room.name} · {time(row.at)}
        </span>
        <span className={`request-chip request-${row.status}`}>
          {statusLabel[row.status] ?? row.status}
        </span>
      </header>
      <p className="request-reason" dir="auto">
        {row.question}
      </p>
      {row.held ? (
        <small>Not sent on its own: {row.held}.</small>
      ) : (
        row.needs_owner && (
          <small>Your pigeon handed this back for you to check first.</small>
        )
      )}
      {row.status === "checking" ? (
        <>
          <small>
            Preparing a draft shares the question and selected project context
            with your provider.
          </small>
          <div className="request-actions">
            <Button disabled={busy} onClick={() => decide("decline")}>
              Decline
            </Button>
            <Button
              disabled={busy}
              variant="primary"
              onClick={() => decide("prepare")}
            >
              Prepare draft
            </Button>
          </div>
        </>
      ) : row.status === "review" ? (
        <>
          <label className="request-field">
            Private draft
            <TextArea
              rows={3}
              value={text}
              onChange={(e) => edit(e.target.value)}
            />
          </label>
          <div className="request-actions">
            <Button
              disabled={busy}
              icon={<X />}
              onClick={() => decide("decline")}
            >
              Decline
            </Button>
            <Button
              disabled={busy || !text.trim()}
              variant="primary"
              icon={<Check />}
              onClick={() => decide("approve")}
            >
              Approve and send
            </Button>
          </div>
        </>
      ) : row.status === "running" ? (
        <div className="request-actions">
          <small role="status">Preparing a private draft…</small>
          <Button
            disabled={busy}
            icon={<X />}
            onClick={() => decide("decline")}
          >
            Cancel draft
          </Button>
        </div>
      ) : (
        <small>
          {row.status === "failed" ? "Couldn’t prepare a draft." : "Checking…"}
        </small>
      )}
      {failed && (
        <p role="alert">
          Couldn’t update this request. Check its status before retrying.
        </p>
      )}
    </section>
  );
}

export function MyPigeon({ api, room }: { api: API; room: Room }) {
  const { all, problem } = useProviders(api);
  const [state, set] = useState<Settings>();
  const [provider, choose] = useState("");
  const [projects, selectProjects] = useState<string[]>([]);
  const [project, pick] = useState("");
  const [sent, log] = useState<Inbox[]>([]);
  const [busy, loading] = useState(false);
  const [error, warn] = useState("");
  const [rev, recheck] = useState(0);
  const [profile, setProfile] = useState<RoomPigeonProfile>({});
  const [auto, setAuto] = useState<Autonomy>();
  useEffect(() => {
    let alive = true;
    if (!state) return;
    api<Autonomy>({ op: "autonomy_get", room: room.id }).then(
      (r) => {
        if (alive) setAuto(r);
      },
      () => {
        if (alive) setAuto(undefined);
      },
    );
    return () => {
      alive = false;
    };
  }, [api, room.id, state]);
  useEffect(() => {
    let alive = true;
    api<Settings>({ op: "ask_settings", room: room.id }).then(
      (r) => {
        if (alive) {
          set(r);
          choose(r.provider ?? "");
          pick(r.projects?.length ? "" : (r.project ?? ""));
          selectProjects(r.projects ?? []);
          setProfile(r.profile ?? {});
        }
      },
      () => {
        if (alive) warn("Couldn’t load permissions.");
      },
    );
    api<Inbox[]>({ op: "ask_log", room: room.id }).then(
      (rows) => {
        if (alive) log(rows.filter((r) => r.room === room.id && r.automatic));
      },
      () => {
        if (alive) warn("Couldn’t read the sent log.");
      },
    );
    return () => {
      alive = false;
    };
  }, [api, room.id, rev]);
  async function save(update: Parameters<API>[0]) {
    loading(true);
    warn("");
    try {
      await api(update);
      recheck((n) => n + 1);
    } catch (e) {
      warn(plainError(e));
    } finally {
      loading(false);
    }
  }
  const active = all?.find((p) => p.id === provider);
  const mine = auto?.rooms.find((r) => r.room === room.id);
  const unchanged =
    state?.configured &&
    state.provider === provider &&
    (projects.length
      ? projects.length === state.projects?.length &&
        projects.every((n) => state.projects?.includes(n))
      : project === state.project);
  return (
    <div className="settings">
      <small>Private to you · {room.name}</small>
      {problem && <p role="alert">Provider status is unavailable.</p>}
      <div className="request-field">
        <span>Provider</span>
        <Select
          label="Provider"
          width="full"
          value={provider}
          placeholder="Choose a provider"
          onChange={choose}
          options={(all ?? []).map((p) => ({
            value: p.id,
            label: providerName(p.id),
            icon: <ProviderIcon id={p.id} size={16} />,
            hint: readiness(p),
            disabled: !p.installed || p.signed_in === false,
          }))}
        />
      </div>
      {state?.library ? (
        <RoomProjects
          api={api}
          room={room.id}
          library={state.library}
          selected={projects}
          legacy={project}
          change={selectProjects}
          refresh={(next) => {
            set(next);
            if (next.projects?.length) pick("");
          }}
        />
      ) : (
        <label className="request-field">
          Project directory
          <TextInput
            value={project}
            onChange={(e) => pick(e.target.value)}
            placeholder="/absolute/path/to/project"
          />
        </label>
      )}
      <p>
        Questions and relevant project material can go to your provider. You
        review replies before sharing unless you turn on more below.
      </p>
      <Button
        variant="primary"
        disabled={
          busy ||
          !state ||
          !active?.installed ||
          active.signed_in === false ||
          (!project.trim() && !projects.length && !state.projects?.length) ||
          unchanged
        }
        onClick={() => {
          if (
            state?.configured &&
            !confirm(
              "Change room access? This cancels pending drafts, clears Pigeon memory and resets trust and automatic replies to Ask.",
            )
          )
            return;
          void save({
            op: "ask_binding",
            room: room.id,
            provider,
            ...(projects.length || state?.projects?.length
              ? { projects }
              : { project: project.trim() }),
          });
        }}
      >
        {state?.projects?.length && !projects.length
          ? "Disconnect projects"
          : "Save for this room"}
      </Button>
      {state && (
        <Button
          disabled={busy}
          icon={<CirclePause />}
          onClick={() => save({ op: "ask_pause", paused: !state.paused })}
        >
          {state.paused ? "Resume auto-replies" : "Pause all auto-replies"}
        </Button>
      )}
      {unchanged && active && mine && (
        <>
          <PigeonRoomProfile
            owner
            key={room.id}
            profile={profile}
            modelEffortSupported={active.id === "codex"}
            apply={(value) => {
              return api({
                op: "ask_profile_set",
                room: room.id,
                ...value,
              }).then(() => {
                setProfile(value);
                recheck((n) => n + 1);
              });
            }}
          />
          <h3>When teammates ask</h3>
          <div className="request-field">
            <span>Your pigeon</span>
            <Select
              label="Your pigeon"
              width="full"
              value={mine.level}
              onChange={(level) =>
                save({ op: "autonomy_set", room: room.id, level })
              }
              options={[
                { value: "ask", label: "Asks you before it starts" },
                { value: "draft", label: "Drafts on its own, you send" },
                { value: "auto", label: "Drafts and sends when allowed" },
              ]}
            />
          </div>
          {mine.stepped_down && (
            <p role="status">
              Switched back to drafts after three replies in a row were held for
              you.
            </p>
          )}
          {mine.level !== "ask" && !mine.provider_cleared && (
            <Checkbox
              label={`Let ${active.id} run with nobody watching`}
              checked={false}
              disabled={busy || active.signed_in !== true}
              onChange={() => {
                if (
                  window.confirm(
                    `Let ${active.id} answer teammates' questions with nobody watching? Questions and project material go to it without you seeing them first. This stops when ${active.id} updates or signs out.`,
                  )
                )
                  save({
                    op: "autonomy_provider",
                    provider: active.id,
                    enabled: true,
                    accept: true,
                  });
              }}
            />
          )}
          {mine.provider_cleared && (
            <Checkbox
              label={`${active.id} can run with nobody watching`}
              checked
              disabled={busy}
              onChange={() =>
                save({
                  op: "autonomy_provider",
                  provider: active.id,
                  enabled: false,
                })
              }
            />
          )}
          {mine.level === "auto" && auto && (
            <small>
              Sent on their own in the last hour: {auto.sent_last_hour} of{" "}
              {auto.cap_per_hour}. Replies with links, paths, code or
              credential-like text always wait for you.
            </small>
          )}
        </>
      )}
      {unchanged && active && (
        <>
          <h3>Trusted teammates</h3>
          {active.signed_in !== true ? (
            <p>Sign in to this provider to trust teammates.</p>
          ) : (
            room.members
              .filter((p) => !p.mine)
              .map((p) => (
                <Checkbox
                  key={p.id}
                  label={`${p.name} · ${p.id.slice(0, 8)}`}
                  checked={state.trusted.includes(p.id)}
                  disabled={busy}
                  onChange={(e) =>
                    save({
                      op: "ask_trust",
                      room: room.id,
                      member: p.id,
                      enabled: e.target.checked,
                    })
                  }
                />
              ))
          )}
        </>
      )}
      <h3>Auto-sent in this room</h3>
      {sent.length ? (
        sent.map((r) => (
          <section key={r.request_id} className="review">
            <small>
              {room.members.find((m) => m.id === r.asker)?.name ??
                r.asker.slice(0, 10)}{" "}
              · {time(r.at, true)}
            </small>
            <p>{r.question}</p>
            <p className="answer">{r.answer}</p>
          </section>
        ))
      ) : (
        <small>No automatic replies yet.</small>
      )}
      {error && <p role="alert">{error}</p>}
    </div>
  );
}
