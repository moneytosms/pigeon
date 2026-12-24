// Decides which mentions and requests deserve a system notification. Pure so
// it can be tested; delivery and permission live in the workspace.
import type { Inbox, Message, Room } from "./view-api.ts";
import { doing, type WatchAgent } from "./watch-model.ts";

export type NotifySettings = {
  enabled: boolean;
  preview: boolean;
  muted: string[];
  /** Alert when a local agent starts to need you. Older daemons omit it. */
  agents?: boolean;
  /** Play a short sound with agent alerts. */
  sound?: boolean;
};
export function presenceNotifications(settings: NotifySettings, mode?: "available" | "dnd" | "auto") {
  return mode === "dnd" || mode === "auto" ? { ...settings, enabled: false } : settings;
}
export type Alert = {
  key: string;
  room: string;
  request?: string;
  /** An agent watch key: the alert opens the Agents page. */
  agent?: string;
  title: string;
  body: string;
};
type View = { room: string; visible: boolean };
type RoomLite = Pick<Room, "id" | "name" | "mentions" | "members">;

const waiting = ["checking", "review"];

function clip(text: string, max = 140) {
  const flat = text.replace(/\s+/g, " ").trim();
  return Array.from(flat).length > max
    ? Array.from(flat).slice(0, max - 1).join("") + "…"
    : flat;
}

function quiet(settings: NotifySettings, room: string, view: View) {
  return (
    !settings.enabled ||
    settings.muted.includes(room) ||
    (view.visible && view.room === room)
  );
}

/// Rooms whose unread mention count went up since the last look.
export function mentionRooms(
  before: RoomLite[] | undefined,
  after: RoomLite[],
  settings: NotifySettings,
  view: View,
) {
  if (!before) return [];
  return after
    .filter((r) => {
      const prior = before.find((p) => p.id === r.id)?.mentions ?? 0;
      return (r.mentions ?? 0) > prior && !quiet(settings, r.id, view);
    })
    .map((r) => r.id);
}

export function mentionAlert(
  room: RoomLite,
  message: Message,
  settings: NotifySettings,
): Alert {
  return {
    key: "mention:" + room.id + ":" + message.id,
    room: room.id,
    title: `${clip(message.name, 48)} mentioned you in #${clip(room.name, 48)}`,
    body: settings.preview ? clip(message.text) : "Open Pigeon to read it.",
  };
}

/// The newest unread message that targets me, if the loaded rows include it.
export function latestMention(rows: Message[], me: string | undefined) {
  if (!me) return undefined;
  for (let i = rows.length - 1; i >= 0; i--) {
    const m = rows[i];
    if (!m.mine && m.target === me && (m.kind === "human" || m.kind === "pigeon"))
      return m;
  }
  return undefined;
}

/// New requests for my pigeon, and drafts that became ready to review.
export function requestAlerts(
  before: Inbox[] | undefined,
  after: Inbox[],
  rooms: RoomLite[],
  settings: NotifySettings,
  view: View & { requests: boolean },
): Alert[] {
  if (!before || !settings.enabled || (view.visible && view.requests)) return [];
  const alerts: Alert[] = [];
  for (const q of after) {
    if (!waiting.includes(q.status) || settings.muted.includes(q.room)) continue;
    const prior = before.find((p) => p.request_id === q.request_id);
    const fresh = !prior;
    const ready = q.status === "review" && prior?.status !== "review";
    if (!fresh && !ready) continue;
    const room = rooms.find((r) => r.id === q.room);
    const asker = clip(
      room?.members.find((m) => m.id === q.asker)?.name ?? "A teammate",
      48,
    );
    const where = room ? ` in #${clip(room.name, 48)}` : "";
    alerts.push({
      key: "request:" + q.request_id + ":" + q.status,
      room: q.room,
      request: q.request_id,
      title: ready
        ? `A draft for ${asker} is ready to review`
        : `${asker} asked your pigeon${where}`,
      body: settings.preview ? clip(q.question) : "Review it in Requests.",
    });
  }
  return alerts;
}

type AgentLite = Pick<
  WatchAgent,
  | "key"
  | "name"
  | "needs_you"
  | "state"
  | "state_at"
  | "why"
  | "tool"
  | "detail"
  | "sub"
  | "quiet"
  | "looping"
  | "place"
  | "asks"
>;

/// Agents that started to need you since the last look: a permission prompt
/// or question, a failure, a possible loop or a long silence. Nothing on the
/// first load, while the Agents page is in front, or with agent alerts off.
export function agentAlerts(
  before: AgentLite[] | undefined,
  after: AgentLite[],
  settings: NotifySettings,
  view: { visible: boolean; agents: boolean },
): Alert[] {
  if (!before || !settings.enabled || settings.agents === false) return [];
  if (view.visible && view.agents) return [];
  const alerts: Alert[] = [];
  for (const a of after) {
    if (!a.needs_you) continue;
    const prior = before.find((p) => p.key === a.key);
    // A new permission prompt counts even if the last look showed another.
    const ask = a.asks?.at(-1)?.id;
    if (prior?.needs_you && (ask === undefined || prior.asks?.some((x) => x.id === ask))) continue;
    const why = doing(a as WatchAgent) || "It needs you.";
    alerts.push({
      key: `agent:${a.key}:${a.state}:${a.state_at}${ask === undefined ? "" : `:${ask}`}`,
      room: "",
      agent: a.key,
      title: `${clip(a.name, 48)} needs you${a.place ? ` in ${clip(a.place, 48)}` : ""}`,
      body: settings.preview ? clip(why) : "Open Agents to see why.",
    });
  }
  return alerts;
}
