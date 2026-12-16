import { useEffect, useState } from "react";
import type { API, Room } from "./view-api.ts";
import { Button, Checkbox, Select, TextInput } from "./ui/components.tsx";
import {
  ageText,
  goalLine,
  LEVELS,
  shareText,
  SUMMARY_MODES,
  teamError,
  toggleGoal,
  type Level,
  type SummaryMode,
  type TeamBoardView,
  type TeamShareView,
} from "./team-board-model.ts";

export function TeamBoard({ api }: { api: API }) {
  const [rooms, setRooms] = useState<Room[]>();
  const [room, pickRoom] = useState<string>();
  const [share, setShare] = useState<TeamShareView>();
  const [team, setTeam] = useState<TeamBoardView>();
  const [problem, warn] = useState("");
  const [busy, pending] = useState(false);
  const [line, write] = useState<string>();
  const [saved, setSaved] = useState(false);

  useEffect(() => {
    let alive = true;
    api<Room[]>({ op: "rooms" }).then(
      (r) => {
        if (!alive) return;
        const shared = r.filter((x) => x.id !== "local" && x.state === "open");
        setRooms(shared);
        if (shared[0]) pickRoom(shared[0].id);
      },
      (e) => alive && warn(e instanceof Error ? e.message : String(e)),
    );
    return () => {
      alive = false;
    };
  }, [api]);

  const load = async (id: string) => {
    const [s, t] = await Promise.all([
      api<TeamShareView>({ op: "team_share_view", room: id }),
      api<TeamBoardView>({ op: "team_board", room: id }),
    ]);
    setShare(s);
    setTeam(t);
  };

  useEffect(() => {
    if (!room) return;
    setShare(undefined);
    load(room).catch((e) => warn(e instanceof Error ? e.message : String(e)));
  }, [room]);

  const run = async (req: Parameters<API>[0]) => {
    pending(true);
    warn("");
    try {
      setShare(await api<TeamShareView>(req));
      setSaved(true);
      return true;
    } catch (e) {
      warn(teamError(e instanceof Error ? e.message : String(e)));
      return false;
    } finally {
      pending(false);
    }
  };

  if (!rooms) return <p>{problem || "Loading…"}</p>;
  if (rooms.length === 0)
    return (
      <p>Join or make a shared room first. Each room has its own team board.</p>
    );

  const update = share?.preview.update;
  return (
    <div className="team-board">
      <label className="team-room">
        Room{" "}
        <Select
          label="Room"
          value={room ?? ""}
          onChange={pickRoom}
          options={rooms.map((r) => ({ value: r.id, label: r.name }))}
        />
      </label>
      {!share ? (
        <p>{problem || "Loading…"}</p>
      ) : (
        <>
          <section aria-label="What you share" className="agent-settings">
            <p>{shareText(share)}</p>
            <div className="agent-row">
              <label>
                Share{" "}
                <Select
                  label="Share"
                  value={share.level}
                  options={LEVELS.map((l) => ({
                    value: l.level,
                    label: l.label,
                  }))}
                  disabled={busy}
                  onChange={(level) =>
                    run({
                      op: "team_share",
                      room: share.room,
                      level: level as Level,
                    })
                  }
                />
              </label>
              <label>
                Summary{" "}
                <Select
                  label="Summary"
                  value={share.summary_mode}
                  options={SUMMARY_MODES.map((m) => ({
                    value: m.mode,
                    label: m.label,
                  }))}
                  disabled={busy}
                  onChange={(summary) =>
                    run({
                      op: "team_share",
                      room: share.room,
                      summary: summary as SummaryMode,
                    })
                  }
                />
              </label>
            </div>
            <div className="team-goals">
              <strong>Goals to share</strong>
              {share.available.length === 0 && (
                <small>Add goals to your board first.</small>
              )}
              {share.available.map((g) => (
                <Checkbox
                  key={g.id}
                  label={g.name}
                  disabled={busy || share.level === "off"}
                  checked={share.level !== "off" && share.goals.includes(g.id)}
                  onChange={() =>
                    run({
                      op: "team_share",
                      room: share.room,
                      goals: toggleGoal(share.goals, g.id).join(","),
                    })
                  }
                />
              ))}
            </div>
            {share.summary_mode !== "never" && (
              <>
                <label>
                  Your line for the room
                  <TextInput
                    dir="auto"
                    maxLength={280}
                    value={line ?? share.summary ?? ""}
                    onChange={(e) => write(e.target.value)}
                  />
                </label>
                <Button
                  type="button"
                  disabled={busy || line === undefined}
                  onClick={async () => {
                    if (
                      await run({
                        op: "team_summary",
                        room: share.room,
                        text: line ?? "",
                      })
                    )
                      write(undefined);
                  }}
                >
                  Save line
                </Button>
              </>
            )}
            {share.proposed && (
              <div className="agent-row">
                <p dir="auto">Your agent suggests: {share.proposed.text}</p>
                <button
                  type="button"
                  disabled={busy}
                  onClick={() =>
                    run({
                      op: "team_summary_review",
                      room: share.room,
                      decision: "approve",
                    })
                  }
                >
                  Approve
                </button>
                <button
                  type="button"
                  disabled={busy}
                  onClick={() =>
                    run({
                      op: "team_summary_review",
                      room: share.room,
                      decision: "decline",
                    })
                  }
                >
                  Decline
                </button>
              </div>
            )}
            {update && (
              <details>
                <summary>
                  Exactly what the room would get ({share.preview.bytes} bytes)
                </summary>
                {update.goals.map((g) => (
                  <div key={g.name}>
                    <strong dir="auto">{g.name}</strong>: {goalLine(g)}
                    {g.items && g.items.length > 0 && (
                      <ul>
                        {g.items.map((i, n) => (
                          <li key={n} dir="auto">
                            {i.t}
                          </li>
                        ))}
                      </ul>
                    )}
                    {!!g.more && <small>and {g.more} more</small>}
                  </div>
                ))}
                {update.summary && <p dir="auto">“{update.summary}”</p>}
              </details>
            )}
            {problem && <p role="alert">{problem}</p>}
            {saved && <small className="hint">Saved</small>}
          </section>
          <section aria-label="Your team">
            {!team || team.people.length === 0 ? (
              <p>No teammate has shared a board here yet.</p>
            ) : (
              <>
                <p>
                  Team: {goalLine({ name: "", ...team.totals })} (fresh updates
                  only)
                </p>
                <div className="board-metrics">
                  {team.people.map((p) => (
                    <section
                      key={p.member}
                      aria-label={p.name}
                      className={p.stale ? "stale" : ""}
                    >
                      <h4 dir="auto">{p.name}</h4>
                      <small>{ageText(p)}</small>
                      {p.goals.map((g) => (
                        <small key={g.name} dir="auto">
                          {g.name}: {goalLine(g)}
                        </small>
                      ))}
                      {p.summary && <p dir="auto">“{p.summary}”</p>}
                    </section>
                  ))}
                </div>
              </>
            )}
          </section>
        </>
      )}
    </div>
  );
}
