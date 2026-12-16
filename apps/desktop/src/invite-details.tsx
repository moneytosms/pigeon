// Under the invite link: when it stops working, a choice of how long it
// lasts, and the host's fingerprint for the joiner to compare.
import { useState } from "react";
import { fingerprint } from "./fingerprint.ts";
import {
  INVITE_DEFAULT,
  INVITE_PRESETS,
  invitePreset,
  timeLeft,
} from "./lifetime.ts";
import { time, type API } from "./view-api.ts";
import { Select } from "./ui/components.tsx";

export type Invite = { link: string; room: string; expires?: number };
type Created = { link: string; expires_at?: number };

export function inviteFrom(room: string, created: Created): Invite {
  const expires = created.expires_at;
  return typeof expires === "number" && Number.isFinite(expires) && expires > 0
    ? { link: created.link, room, expires }
    : { link: created.link, room };
}

export function InviteDetails({
  api,
  invite,
  choose,
  me,
  replaced,
}: {
  api: API;
  invite: Invite;
  // Set when the daemon accepts an invite lifetime.
  choose: boolean;
  me?: string;
  replaced: (next: Invite) => void;
}) {
  const [lasts, setLasts] = useState(INVITE_DEFAULT);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState(false);
  const print = fingerprint(me);
  async function change(seconds: number) {
    const previous = lasts;
    setLasts(seconds);
    setBusy(true);
    setError(false);
    try {
      const created = await api<Created>({
        op: "invite",
        room: invite.room,
        expires: seconds,
      });
      replaced(inviteFrom(invite.room, created));
    } catch {
      setLasts(previous);
      setError(true);
    } finally {
      setBusy(false);
    }
  }
  return (
    <div className="invite-details">
      {invite.expires && (
        <p>
          Works once, until {time(invite.expires, true)} (
          {timeLeft(invite.expires, Date.now() / 1000)}).
        </p>
      )}
      {choose && (
        <label>
          Link lasts
          <Select
            label="Link lasts"
            value={String(invitePreset(lasts))}
            options={INVITE_PRESETS.map((p) => ({
              value: String(p.seconds),
              label: p.label,
              disabled: busy,
            }))}
            onChange={(v) => void change(Number(v))}
          />
          <small>
            Changing this makes a new link. The old one stops working.
          </small>
        </label>
      )}
      {error && (
        <p role="alert">
          Couldn’t make a new link. The current one still works.
        </p>
      )}
      {print && (
        <p>
          Your fingerprint: <code>{print}</code>. The person joining sees it
          too.
        </p>
      )}
    </div>
  );
}
