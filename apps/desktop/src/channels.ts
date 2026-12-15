// Channel list shapes and the pure rules the sidebar and the owner's channel
// sheet follow. Every string here is plain text from the room host: show it
// as text, never as markup or instructions.
export const CONTEXT_FIELDS = [
  ["purpose", "Purpose"],
  ["repository", "Repository"],
  ["workstream", "Workstream"],
  ["conventions", "Conventions"],
  ["owners", "Owners"],
] as const;
export type ContextField = (typeof CONTEXT_FIELDS)[number][0];
export type Context = Partial<Record<ContextField, string | null>>;
export type Channel = {
  id: string;
  name: string;
  category?: string | null;
  archived?: boolean;
  general?: boolean;
  position?: number;
  topic?: string | null;
  context?: Context | null;
  pins?: string[] | null;
};
export type ChannelList = {
  room: string;
  owner: boolean;
  version: number;
  channels: Channel[];
};
export type Group = { category: string; channels: Channel[] };

// Open channels grouped by category, in the host's order. Uncategorized
// channels come first; each category appears where its first channel is.
export function groupChannels(channels: Channel[]) {
  const groups: Group[] = [{ category: "", channels: [] }];
  for (const c of channels) {
    if (c.archived) continue;
    const category = c.category ?? "";
    let group = groups.find((g) => g.category === category);
    if (!group) groups.push((group = { category, channels: [] }));
    group.channels.push(c);
  }
  return {
    groups: groups.filter((g) => g.channels.length),
    archived: channels.filter((c) => c.archived),
  };
}

// The 1-based position to send with channel_move so the channel swaps with
// its neighbour in the same visible group, or undefined at either end.
export function moveTarget(
  channels: Channel[],
  id: string,
  step: -1 | 1,
): number | undefined {
  const from = channels.findIndex((c) => c.id === id);
  if (from < 0 || channels[from].archived) return;
  const { groups } = groupChannels(channels);
  const group = groups.find((g) => g.channels.some((c) => c.id === id));
  if (!group) return;
  const at = group.channels.findIndex((c) => c.id === id);
  const neighbour = group.channels[at + step];
  if (!neighbour) return;
  return channels.findIndex((c) => c.id === neighbour.id) + 1;
}

// The channel to show: the one picked if it still exists, else #general.
export function currentChannel(
  list: ChannelList | undefined,
  picked: string,
  room: string,
): Channel | undefined {
  if (!list || list.room !== room) return;
  return (
    list.channels.find((c) => c.id === picked) ??
    list.channels.find((c) => c.general || c.id === room) ??
    list.channels[0]
  );
}

const UNSAFE = /[\p{Cc}\u061c\u200e\u200f\u2028-\u202e\u2066-\u2069]/u;
const bytes = (s: string) => new TextEncoder().encode(s).length;

export function cleanChannelName(input: string) {
  return input.trim().replace(/^#+/, "");
}
// Mirrors the daemon: 1 to 32 visible characters, no spaces or leading #,
// and not shaped like a channel ID.
export function validChannelName(name: string) {
  return (
    !!name &&
    Array.from(name).length <= 32 &&
    bytes(name) <= 100 &&
    !name.startsWith("#") &&
    !/\s/u.test(name) &&
    !UNSAFE.test(name) &&
    !/^[0-9a-f]{32}$/.test(name.toLowerCase())
  );
}
export function validCategory(category: string) {
  return (
    category === "" ||
    (category === category.trim() &&
      Array.from(category).length <= 40 &&
      bytes(category) <= 100 &&
      !UNSAFE.test(category))
  );
}
// Topics and context fields: one line of visible text, at most 200 bytes.
// An empty value clears the field.
export function validNote(note: string) {
  return note === "" || (note === note.trim() && bytes(note) <= 200 && !UNSAFE.test(note));
}

export function contextRows(context: Context | null | undefined) {
  return CONTEXT_FIELDS.flatMap(([key, label]) => {
    const value = context?.[key];
    return value ? [{ key, label, value }] : [];
  });
}

export function pinned(channel: Channel | undefined, message: string) {
  return !!channel?.pins?.includes(message);
}

// The friendliest refusal text for a channel error code.
export function channelError(code: string) {
  switch (code) {
    case "channel_exists":
      return "A channel with that name already exists, maybe archived.";
    case "channel_limit":
      return "This room already has the most channels it can hold.";
    case "channel_archived":
      return "That channel is archived. Reopen it first.";
    case "invalid_name":
      return "Use up to 32 characters with no spaces.";
    case "invalid_category":
      return "Use a category of up to 40 characters.";
    case "invalid_topic":
    case "invalid_context":
      return "Use one line of up to 200 bytes for each field.";
    case "pin_limit":
      return "This channel already has 50 pins. Unpin one first.";
    case "not_owner":
      return "Only the room host can change channels.";
    default:
      return "Couldn’t change the channel. Check your connection and try again.";
  }
}
