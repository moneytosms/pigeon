// Room settings: name, end time, ending or leaving, and this room's pigeon
// pause and clear. Each part shows only when the daemon offers it.
import { useEffect, useState } from "react";
import { Check, CirclePause, DoorOpen, Eraser, Play, Power } from "lucide-react";
import type { Capabilities } from "./capabilities.ts";
import { END_PRESETS, timeLeft } from "./lifetime.ts";
import { time, type API, type Request, type Room, type Settings } from "./view-api.ts";

export function RoomSettings({
  api,
  room,
  caps,
  done,
  closed,
}: {
  api: API;
  room: Room;
  caps: Capabilities;
  done: () => void;
  // The room is gone from this device (ended or left); close the sheet.
  closed: () => void;
}) {
  const [name, setName] = useState(room.name);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [pigeon, setPigeon] = useState<Settings>();
  const [rev, reload] = useState(0);
  const now = Date.now() / 1000;
  useEffect(() => {
    if (!caps.roomPause) return;
    let live = true;
    api<Settings>({ op: "ask_settings", room: room.id }).then(
      (s) => live && setPigeon(s),
      () => live && setError("Couldn’t read this room’s pigeon settings."),
    );
    return () => {
      live = false;
    };
  }, [api, room.id, caps.roomPause, rev]);
  async function act(request: Request, reason: string, after?: () => void) {
    if (busy) return;
    setBusy(true);
    setError("");
    try {
      await api(request);
      reload((n) => n + 1);
      done();
      after?.();
    } catch {
      setError(reason);
    } finally {
      setBusy(false);
    }
  }
  const ends = typeof room.ends === "number" ? room.ends : undefined;
  const lifetime = caps.lifetime && (room.state === "open" || room.state === "offline");
  const trimmed = name.trim();
  return (
    <div className="settings room-settings">
      {lifetime && room.owner && (
        <form
          onSubmit={(e) => {
            e.preventDefault();
            if (trimmed && trimmed !== room.name)
              void act(
                { op: "room_rename", room: room.id, name: trimmed },
                "Use a shorter name without line breaks.",
              );
          }}
        >
          <label>
            Room name
            <input
              required
              maxLength={40}
              autoComplete="off"
              value={name}
              onChange={(e) => setName(e.target.value)}
            />
          </label>
          <button
            className="ui-btn ui-btn-secondary"
            disabled={busy || !trimmed || trimmed === room.name}
          >
            <Check />
            Rename for everyone
          </button>
        </form>
      )}
      {caps.lifetime && (
        <section aria-labelledby="room-end">
          <h3 id="room-end">End time</h3>
          <p>
            {ends
              ? `Ends ${time(ends, true)} (${timeLeft(ends, now)}). Messages are then deleted.`
              : "No end time. The room lasts until the host ends it."}
          </p>
          {lifetime && room.owner && ends !== undefined && (
            <div className="row wrap" role="group" aria-label="Change the end time">
              {END_PRESETS.map((p) => (
                <button
                  key={p.value}
                  disabled={busy}
                  aria-label={p.value === "none" ? undefined : "Extend by " + p.label}
                  onClick={() =>
                    act(
                      { op: "room_extend", room: room.id, ends: p.value },
                      "Couldn’t change the end time. The room may have ended.",
                    )
                  }
                >
                  {p.value === "none" ? "Remove end time" : "+" + p.label}
                </button>
              ))}
            </div>
          )}
          {lifetime && room.owner && (
            <button
              className="danger"
              disabled={busy}
              onClick={() => {
                if (
                  confirm(
                    `End “${room.name}” for everyone now? Its messages are deleted from every device that syncs. This can’t be undone.`,
                  )
                )
                  void act(
                    { op: "room_end", room: room.id },
                    "Couldn’t end the room. Try again.",
                    closed,
                  );
              }}
            >
              <Power />
              End room now
            </button>
          )}
          {lifetime && !room.owner && (
            <button
              className="danger"
              disabled={busy}
              onClick={() => {
                if (
                  confirm(
                    `Leave “${room.name}”? Your copy of its messages is deleted and you can’t rejoin with a new link.`,
                  )
                )
                  void act(
                    { op: "room_leave", room: room.id },
                    "Couldn’t leave the room. Try again.",
                    closed,
                  );
              }}
            >
              <DoorOpen />
              Leave room
            </button>
          )}
        </section>
      )}
      {caps.roomPause && (
        <section aria-labelledby="room-pigeon">
          <h3 id="room-pigeon">Your pigeon in this room</h3>
          <p>
            {pigeon?.room_paused
              ? "Paused here. Nothing is drafted or sent in this room, even replies you approve."
              : "Active here, within your trust and approval settings."}
            {pigeon?.paused && " Your pigeon is also paused in every room."}
          </p>
          <div className="row wrap">
            <button
              disabled={busy || !pigeon}
              onClick={() =>
                act(
                  { op: "ask_pause", room: room.id, paused: !pigeon?.room_paused },
                  "Couldn’t change the pause. Try again.",
                )
              }
            >
              {pigeon?.room_paused ? <Play /> : <CirclePause />}
              {pigeon?.room_paused ? "Resume here" : "Pause here"}
            </button>
            <button
              className="danger"
              disabled={busy}
              onClick={() => {
                if (
                  confirm(
                    "Clear your pigeon for this room? Its project, trusted teammates, queued requests and sent log are forgotten. Nothing is posted to the room.",
                  )
                )
                  void act(
                    { op: "ask_clear", room: room.id },
                    "Couldn’t clear the pigeon for this room.",
                  );
              }}
            >
              <Eraser />
              Clear pigeon data
            </button>
          </div>
        </section>
      )}
      {error && <p role="alert">{error}</p>}
    </div>
  );
}
