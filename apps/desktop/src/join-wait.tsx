// The joiner's waiting screen: what they asked to join and whose key will
// approve them, on one screen, with nothing more to do but wait.
import { DoorOpen } from "lucide-react";
import { fingerprint, knownRoomName } from "./fingerprint.ts";
import type { Room } from "./view-api.ts";

export function JoinWaiting({
  room,
  host,
  cancel,
}: {
  room: Room;
  // The host key the invite link named, when this window saw the link.
  host?: string;
  cancel?: () => void;
}) {
  const name = knownRoomName(room.name);
  const print = fingerprint(host);
  return (
    <section className="joining" role="status" aria-live="polite">
      <p className="state">Waiting for the host to approve you. Keep this window open.</p>
      <dl>
        <div>
          <dt>Room</dt>
          <dd dir="auto">{name ?? "Shown once the host approves you"}</dd>
        </div>
        {print && (
          <div>
            <dt>Host fingerprint</dt>
            <dd>
              <code>{print}</code>
            </dd>
          </div>
        )}
      </dl>
      {print && (
        <small>
          Ask the host to check that this matches the fingerprint on their invite screen.
        </small>
      )}
      {cancel && (
        <button onClick={cancel}>
          <DoorOpen />
          Cancel request
        </button>
      )}
    </section>
  );
}
