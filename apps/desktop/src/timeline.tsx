import { useLayoutEffect, useRef } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { Pin, Reply } from "lucide-react";
import type { Channel, Message, Person } from "./model.ts";

function text(body: string) {
  return body
    .split("`")
    .map((part, i, arr) =>
      i % 2 && i < arr.length - 1 ? (
        <code key={i}>{part}</code>
      ) : i % 2 ? (
        "`" + part
      ) : (
        part
      ),
    );
}
function content(m: Message) {
  let pos = 0;
  const parts = m.mentions.map((t) => {
    const before = m.body.slice(pos, t.start);
    pos = t.end;
    return (
      <span key={t.start}>
        {text(before)}
        <mark>{m.body.slice(t.start, t.end)}</mark>
      </span>
    );
  });
  return (
    <>
      {parts}
      {text(m.body.slice(pos))}
    </>
  );
}
export function Avatar({ person }: { person: Person }) {
  return (
    <span className={"avatar " + person.color} aria-hidden="true">
      {person.name[0]}
    </span>
  );
}
const clock = new Intl.DateTimeFormat(undefined, {
  hour: "2-digit",
  minute: "2-digit",
});

type Props = {
  channel: Channel;
  members: Person[];
  reply: (id: string) => void;
  pin: (id: string) => void;
  target: { id: string } | null;
};
export function Timeline({ channel, members, reply, pin, target }: Props) {
  const box = useRef<HTMLDivElement>(null);
  const list = channel.messages;
  const view = useVirtualizer({
    count: list.length,
    getScrollElement: () => box.current,
    estimateSize: () => 86,
    getItemKey: (i) => list[i].id,
    overscan: 6,
  });
  useLayoutEffect(() => {
    const i = target
      ? list.findIndex((m) => m.id === target.id)
      : list.length - 1;
    if (i >= 0) view.scrollToIndex(i, { align: target ? "center" : "end" });
  }, [target, list.length, view]);
  const people = new Map(members.map((p) => [p.id, p]));
  const byId = new Map(list.map((m) => [m.id, m]));
  return (
    <div
      className="timeline"
      role="region"
      aria-label={"Messages in " + channel.name}
      tabIndex={0}
      ref={box}
    >
      {!list.length ? (
        <div className="empty">
          <h2>#{channel.name}</h2>
          {channel.topic}
          <p>Start the conversation.</p>
        </div>
      ) : (
        <div style={{ height: view.getTotalSize(), position: "relative" }}>
          {view.getVirtualItems().map((row) => {
            const m = list[row.index],
              prev = list[row.index - 1],
              author = people.get(m.author)!;
            const day =
              !prev ||
              new Date(prev.at).toDateString() !==
                new Date(m.at).toDateString();
            const grouped =
              !day &&
              !m.replyTo &&
              prev.author === m.author &&
              m.origin === "human" &&
              prev.origin === m.origin &&
              m.at - prev.at < 300000;
            const parent = m.replyTo ? byId.get(m.replyTo) : null;
            return (
              <div
                key={m.id}
                ref={view.measureElement}
                data-index={row.index}
                style={{
                  position: "absolute",
                  width: "100%",
                  top: 0,
                  transform: "translateY(" + row.start + "px)",
                }}
              >
                {day && (
                  <div className="day">
                    {new Date(m.at).toLocaleDateString(undefined, {
                      weekday: "long",
                      month: "short",
                      day: "numeric",
                    })}
                  </div>
                )}
                <article
                  className={
                    (grouped ? "grouped " : "") +
                    (target?.id === m.id ? "jump" : "")
                  }
                  aria-label={
                    author.name + (m.origin === "pigeon" ? " · pigeon" : "")
                  }
                >
                  {grouped ? (
                    <time>{clock.format(m.at)}</time>
                  ) : (
                    <Avatar person={author} />
                  )}
                  <div>
                    {parent && (
                      <div className="snippet">
                        ↳ {people.get(parent.author)?.name}
                        {parent.origin === "pigeon" ? " · pigeon" : ""}:{" "}
                        {parent.body}
                      </div>
                    )}
                    {!grouped && (
                      <header>
                        <strong>{author.name}</strong>
                        {m.origin === "pigeon" && (
                          <span className="badge">pigeon · sample</span>
                        )}
                        <time>{clock.format(m.at)}</time>
                      </header>
                    )}
                    <div className="body" dir="auto">
                      {content(m)}
                      {m.pinned && (
                        <Pin className="pinned" aria-label="Pinned" />
                      )}
                    </div>
                  </div>
                  <div className="actions">
                    <button
                      title="Reply"
                      aria-label="Reply"
                      onClick={() => reply(m.id)}
                    >
                      <Reply />
                    </button>
                    <button
                      title={m.pinned ? "Unpin" : "Pin"}
                      aria-label={m.pinned ? "Unpin" : "Pin"}
                      onClick={() => pin(m.id)}
                    >
                      <Pin />
                    </button>
                  </div>
                </article>
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}
