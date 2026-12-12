// A view model, not an IPC contract. Browser demo state lives only in this tab.
export type Person = { id: string; name: string; color: string };
export type Mention = { start: number; end: number; memberId: string };
export type Draft = { body: string; mentions: Mention[]; replyTo?: string };
export type Message = Draft & {
  id: string;
  author: string;
  origin: "human" | "pigeon";
  at: number;
  pinned?: boolean;
};
export type Channel = {
  id: string;
  name: string;
  topic: string;
  category: string;
  messages: Message[];
};
export type Room = {
  id: string;
  name: string;
  members: Person[];
  channels: Channel[];
};
export const empty: Draft = { body: "", mentions: [] };
export const me: Person = { id: "me", name: "You", color: "iris" };
export const maxBytes = 32768;
export function allowed(body: string) {
  return !!body.trim() && new TextEncoder().encode(body).length <= maxBytes;
}

// Keep only tokens entirely outside the replacement. Bare/pasted names never
// turn into mentions. Positions use textarea UTF-16 offsets, not wire offsets.
export function edit(
  draft: Draft,
  body: string,
  start: number,
  end: number,
): Draft {
  const delta = body.length - draft.body.length;
  if (
    start < 0 ||
    end < start ||
    end + delta < start ||
    body.slice(0, start) !== draft.body.slice(0, start) ||
    body.slice(end + delta) !== draft.body.slice(end)
  )
    return { ...draft, body, mentions: [] };
  const mentions = draft.mentions.flatMap((t) =>
    t.end <= start
      ? [t]
      : t.start >= end
        ? [{ ...t, start: t.start + delta, end: t.end + delta }]
        : [],
  );
  return { ...draft, body, mentions };
}
export function query(body: string, caret: number) {
  const line = body.slice(0, caret);
  if (line.includes("`") || /^\s*>/.test(line.split("\n").at(-1) ?? "")) return;
  return line.match(/(?:^|\s)@([\p{L}\p{N}_-]*)$/u)?.[1];
}
export function choose(draft: Draft, person: Person, caret: number): Draft {
  const term = query(draft.body, caret);
  if (term === undefined) return draft;
  const start = caret - term.length - 1;
  const label = "@" + person.name;
  const result = edit(
    draft,
    draft.body.slice(0, start) + label + " " + draft.body.slice(caret),
    start,
    caret,
  );
  return {
    ...result,
    mentions: [
      ...result.mentions,
      { memberId: person.id, start, end: start + label.length },
    ].sort((a, b) => a.start - b.start),
  };
}

export interface ChatAdapter {
  readonly kind: "local-demo";
  rooms(): Room[];
  post(roomId: string, channelId: string, draft: Draft): Message;
  togglePin(roomId: string, channelId: string, messageId: string): void;
  createRoom(name: string): Room;
}

function channels(id: string): Channel[] {
  return [
    ["general", "Announcements & team updates"],
    ["frontend", "Layouts, components & accessibility"],
    ["backend", "API contracts, auth & sessions"],
    ["integration", "Staging and release notes"],
    ["decisions", "Agreements and tradeoffs"],
    ["off-topic", "Everything else"],
  ].map(([name, topic], i) => ({
    id: id + "-" + name,
    name,
    topic,
    category: i < 4 ? "Project" : "Team",
    messages: [],
  }));
}
export function demo(): ChatAdapter {
  const maya = { id: "m", name: "Maya", color: "mint" },
    arjun = { id: "a", name: "Arjun", color: "peach" },
    dev = { id: "d", name: "Dev", color: "sky" };
  const rooms: Room[] = [
    {
      id: "bh",
      name: "BeachHack",
      members: [me, maya, arjun, dev],
      channels: channels("bh"),
    },
    {
      id: "rd",
      name: "Reading room",
      members: [me, maya],
      channels: channels("rd"),
    },
  ];
  const initial = rooms[0].channels[2];
  const now = Date.now();
  function sample(
    author: Person,
    body: string,
    minutes: number,
    props: Partial<Message> = {},
  ) {
    initial.messages.push({
      id: "sample-" + initial.messages.length,
      author: author.id,
      body,
      mentions: [],
      origin: "human",
      at: now - minutes * 60000,
      ...props,
    });
  }
  sample(
    maya,
    "The sign-in screen is ready. I added a retry state for slow connections.",
    28,
  );
  sample(arjun, "Nice! I’ve pushed the API contract.", 26);
  sample(arjun, "Use `POST /v1/login` for the first request.", 25, {
    pinned: true,
  });
  sample(me, "@Arjun can we hook up the form now?", 18, {
    mentions: [{ memberId: "a", start: 0, end: 6 }],
  });
  sample(
    arjun,
    "Login is ready to integrate. Refresh token tests are still running.",
    17,
    { origin: "pigeon" },
  );
  sample(
    maya,
    "I’ll take the happy path. Can someone try an expired session?",
    12,
  );
  sample(dev, "On it. I’ll check the redirect on mobile too.", 8, {
    replyTo: "sample-5",
  });
  function lookup(r: string, c: string) {
    const room = rooms.find((x) => x.id === r),
      channel = room?.channels.find((x) => x.id === c);
    if (!room || !channel) throw new Error("Channel unavailable");
    return { room, channel };
  }
  return {
    kind: "local-demo",
    rooms: () => structuredClone(rooms),
    createRoom(name) {
      if (!name.trim() || name.length > 48 || rooms.length >= 20)
        throw new Error(
          "Choose a name up to 48 characters. Demo limit: 20 rooms.",
        );
      const id = crypto.randomUUID();
      const room = {
        id,
        name: name.trim(),
        members: [me],
        channels: channels(id),
      };
      rooms.push(room);
      return structuredClone(room);
    },
    post(r, c, draft) {
      const { room, channel } = lookup(r, c);
      if (!allowed(draft.body))
        throw new Error("Enter a message up to 32 KiB.");
      if (
        draft.replyTo !== undefined &&
        !channel.messages.some((x) => x.id === draft.replyTo)
      )
        throw new Error("Reply unavailable");
      if (channel.messages.length >= 10000)
        throw new Error("Demo full. Reload to reset.");
      let last = 0;
      const mentions = draft.mentions.filter((t) => {
        const person = room.members.find((m) => m.id === t.memberId);
        if (
          !person ||
          t.start < last ||
          t.end > draft.body.length ||
          draft.body.slice(t.start, t.end) !== "@" + person.name
        )
          return false;
        last = t.end;
        return true;
      });
      const msg: Message = {
        id: crypto.randomUUID(),
        body: draft.body,
        mentions: structuredClone(mentions),
        replyTo: draft.replyTo,
        origin: "human",
        author: me.id,
        at: Date.now(),
      };
      channel.messages.push(msg);
      return structuredClone(msg);
    },
    togglePin(r, c, id) {
      const msg = lookup(r, c).channel.messages.find((x) => x.id === id);
      if (!msg) throw new Error("Message unavailable");
      msg.pinned = !msg.pinned;
    },
  };
}
