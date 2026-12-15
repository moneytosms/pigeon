import { useEffect, useLayoutEffect, useRef, useState } from "react";
import {
  ArrowDown,
  AtSign,
  Bird,
  CheckCheck,
  Clock3,
  Send,
  X,
} from "lucide-react";
import { useEmoji } from "./emoji.tsx";
import { usePigeonMentions } from "./pigeon-mentions.tsx";
import { bodyOk } from "./message.ts";
import { receiptText, requestState, visibleRows } from "./request-state.ts";
import {
  initials,
  time,
  type API,
  type Message,
  type Person,
} from "./view-api.ts";

export function ChatHistory({
  rows,
  emptyHint = "Write the first one below.",
}: {
  rows: Message[];
  emptyHint?: string;
}) {
  const end = useRef(true);
  const [jump, showJump] = useState(false);
  const pane = useRef<HTMLDivElement>(null);
  const [now, setNow] = useState(() => Date.now() / 1000);
  const hasQuestions = rows.some((row) => row.mine && row.kind === "human" && !!row.target);
  useEffect(() => {
    if (!hasQuestions) return;
    const timer = setInterval(() => setNow(Date.now() / 1000), 5000);
    return () => clearInterval(timer);
  }, [hasQuestions]);
  const visible = visibleRows(rows);
  const last = visible.at(-1);
  useLayoutEffect(() => {
    if (!pane.current || !end.current) return;
    pane.current.scrollTop = pane.current.scrollHeight;
  }, [last?.id, last?.delivered]);
  function follow() {
    end.current = true;
    showJump(false);
    if (pane.current) pane.current.scrollTop = pane.current.scrollHeight;
  }
  return (
    <div className="history-frame">
      <div
        className="history"
        role="log"
        aria-label="Messages"
        aria-live="polite"
        ref={pane}
        tabIndex={0}
        onScroll={(e) => {
          const box = e.currentTarget;
          end.current =
            box.scrollHeight - box.scrollTop - box.clientHeight < 64;
          showJump(!end.current);
        }}
      >
        {!visible.length && (
          <div className="start">
            <strong>No messages yet</strong>
            <span>{emptyHint}</span>
          </div>
        )}
        {visible.map((m, i) => {
          const prev = visible[i - 1];
          const progress = requestState(m, rows, now);
          const date = new Date(m.at * 1000).toDateString();
          const newDate =
            !prev || date !== new Date(prev.at * 1000).toDateString();
          const grouped =
            !newDate &&
            prev.author === m.author &&
            prev.kind === m.kind &&
            prev.name === m.name &&
            m.at >= prev.at &&
            m.at - prev.at < 300 &&
            m.kind !== "pigeon";
          return (
            <div key={m.id}>
              {newDate && (
                <div className="date">
                  <span>
                    {date === new Date().toDateString() ? "Today" : date}
                  </span>
                </div>
              )}
              <article
                className={
                  "line " +
                  (m.mine ? "own " : "their ") +
                  (grouped ? "grouped" : "")
                }
              >
                {!m.mine &&
                  (!grouped ? (
                    <span className="badge" aria-hidden="true">
                      {initials(m.name)}
                    </span>
                  ) : (
                    <span className="gap" />
                  ))}
                <div className="speech">
                  {!grouped && (
                    <div className="attribution">
                      <strong dir="auto">{m.mine ? "You" : m.name}</strong>
                      {m.kind === "pigeon" && (
                        <span className="pigeon-label">
                          <Bird /> pigeon
                        </span>
                      )}
                    </div>
                  )}
                  <div className="bubble">
                    <span dir="auto">{receiptText(m) ?? m.text}</span>
                    <small title={time(m.at, true)}>
                      {time(m.at)}
                      {m.mine &&
                        (m.delivered ? (
                          <CheckCheck aria-label="Delivered" />
                        ) : (
                          <Clock3 aria-label="Pending" />
                        ))}
                    </small>
                  </div>
                  {progress && <small className="request-state">{progress}</small>}
                </div>
              </article>
            </div>
          );
        })}
      </div>
      {jump && (
        <button className="jump" onClick={follow}>
          <ArrowDown />
          Jump to latest
        </button>
      )}
    </div>
  );
}

export function WriteMessage({
  api,
  room,
  members,
  sent,
}: {
  api: API;
  room: string;
  members: Person[];
  sent: () => void;
}) {
  const [draft, edit] = useState("");
  const [target, ask] = useState<string>();
  const [busy, sending] = useState(false);
  const [failed, fail] = useState(false);
  const input = useRef<HTMLTextAreaElement>(null);
  const candidates = members.filter((m) => !m.mine && !m.guest);
  const chosen = candidates.find((m) => m.id === target);
  const emoji = useEmoji(input, draft, edit);
  const mention = usePigeonMentions(candidates, draft, (id, text, cursor) => {
    ask(id);
    edit(text);
    requestAnimationFrame(() => {
      input.current?.focus();
      input.current?.setSelectionRange(cursor, cursor);
    });
  });
  const invalid = !bodyOk(draft) || (!!target && !chosen);
  async function submit() {
    if (invalid || busy) return;
    sending(true);
    fail(false);
    mention.close();
    emoji.close();
    try {
      await api({
        op: "send",
        room,
        text: draft,
        ...(chosen ? { target: chosen.id } : {}),
      });
      edit("");
      ask(undefined);
      sent();
    } catch {
      fail(true);
    } finally {
      sending(false);
      requestAnimationFrame(() => input.current?.focus());
    }
  }
  return (
    <div className="write">
      {target && (
        <div className="target">
          <Bird />
          {chosen
            ? "Ask @" + chosen.name + "’s pigeon"
            : "This teammate left. Clear the tag first."}
          <button aria-label="Clear tag" onClick={() => ask(undefined)}>
            <X />
          </button>
        </div>
      )}
      {failed && (
        <p role="alert">
          Couldn’t send. Your draft is here. Check the room before trying again.
        </p>
      )}
      {draft.trim() && !bodyOk(draft) && (
        <p role="alert">Use up to 16 lines and 4,096 bytes of plain text.</p>
      )}
      <div className="compose">
        {mention.menu}
        {emoji.menu}
        {candidates.length > 0 && (
          <button
            aria-label="Ask a teammate"
            title="Ask a teammate"
            disabled={busy}
            onClick={() => {
              const box = input.current;
              if (!box) return;
              box.focus();
              if (
                box.selectionStart &&
                !/\s/.test(box.value[box.selectionStart - 1])
              )
                box.setRangeText(
                  " ",
                  box.selectionStart,
                  box.selectionEnd,
                  "end",
                );
              box.setRangeText(
                "@",
                box.selectionStart,
                box.selectionEnd,
                "end",
              );
              box.dispatchEvent(
                new InputEvent("input", {
                  bubbles: true,
                  inputType: "insertText",
                  data: "@",
                }),
              );
            }}
          >
            <AtSign />
          </button>
        )}
        <textarea
          ref={input}
          value={draft}
          readOnly={busy}
          rows={Math.min(6, draft.split("\n").length)}
          aria-label="Message"
          placeholder={chosen ? "Ask a question…" : "Write a message…"}
          aria-controls={mention.controls ?? emoji.controls}
          aria-activedescendant={mention.selected ?? emoji.selected}
          onBlur={() => {
            mention.close();
            emoji.close();
          }}
          onKeyDown={(e) => {
            if (
              busy ||
              e.nativeEvent.isComposing ||
              e.keyCode === 229 ||
              mention.key(e) ||
              emoji.key(e)
            )
              return;
            if (e.key === "Enter" && !e.shiftKey) {
              e.preventDefault();
              void submit();
            } else if (e.key === "Escape") ask(undefined);
          }}
          onChange={(e) => {
            if (emoji.change(e)) return;
            mention.change(e);
            edit(e.currentTarget.value);
            fail(false);
          }}
        />
        <button
          className="primary"
          disabled={invalid || busy}
          aria-label={chosen ? "Send question" : "Send"}
          onClick={submit}
        >
          <Send />
        </button>
      </div>
      <small className="hint" aria-hidden="true">
        Enter to send · Shift+Enter for a new line
        {candidates.length > 0 && " · @ to ask a teammate’s pigeon"}
      </small>
    </div>
  );
}
