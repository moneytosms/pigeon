// Unread state is a private per-device cursor kept by the daemon. These
// helpers only decide what to show and when to advance that cursor.
import type { Room } from "./view-api.ts";

export function badge(room: Pick<Room, "unread" | "mentions">) {
  const unread = room.unread ?? 0;
  const mentions = room.mentions ?? 0;
  if (mentions > 0)
    return {
      text: "@" + mentions,
      mention: true,
      label:
        mentions === 1
          ? "1 unread mention"
          : mentions + " unread mentions",
    };
  if (unread > 0)
    return {
      text: unread > 99 ? "99+" : String(unread),
      mention: false,
      label: unread === 1 ? "1 unread message" : unread + " unread messages",
    };
  return undefined;
}

export function totalUnread(rooms: Pick<Room, "unread">[]) {
  return rooms.reduce((sum, r) => sum + (r.unread ?? 0), 0);
}

export function title(rooms: Pick<Room, "unread">[]) {
  const n = totalUnread(rooms);
  return n > 0 ? `(${n > 99 ? "99+" : n}) Pigeon` : "Pigeon";
}

// Mark read only when the person can actually see the newest message.
export function shouldMarkRead(state: {
  unread: number;
  atEnd: boolean;
  visible: boolean;
  last?: string;
  marked?: string;
}) {
  return (
    state.unread > 0 &&
    state.atEnd &&
    state.visible &&
    !!state.last &&
    state.last !== state.marked
  );
}
