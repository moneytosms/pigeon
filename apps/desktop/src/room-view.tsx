import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import {
  ArrowDown,
  ArrowUp,
  AtSign,
  Check,
  CheckCheck,
  Clock3,
  Reply,
  Send,
  X,
} from "lucide-react";
import { useEmoji } from "./emoji.tsx";
import { Carrier } from "./carrier.tsx";
import { ChatMarkdown } from "./chat-markdown.tsx";
import { usePigeonMentions } from "./pigeon-mentions.tsx";
import { bodyOk } from "./message.ts";
import { receiptText, requestState, visibleRows } from "./request-state.ts";
import { shouldMarkRead } from "./unread.ts";
import type { ReplyChip } from "./reply.ts";
import {
  initials,
  time,
  type API,
  type Message,
  type Person,
} from "./view-api.ts";

export function ChatHistory({
  rows,
  firstUnread,
  unread = 0,
  read,
  above,
  tools,
  emptyHint = "Write the first one below.",
  alone = false,
}: {
  rows: Message[];
  // Nobody else is in the room: a sent message is saved, not delivered.
  alone?: boolean;
  firstUnread?: string | null;
  unread?: number;
  read?: (through: string) => void;
  // Optional extras from newer daemons: a quote or pin mark above a
  // message, and per-message buttons such as Reply or Pin.
  above?: (m: Message) => ReactNode;
  tools?: (m: Message) => ReactNode;
  emptyHint?: string;
}) {
  const end = useRef(true);
  const [jump, showJump] = useState(false);
  const pane = useRef<HTMLDivElement>(null);
  // Keep the divider where it was when the room opened, even after the
  // cursor moves, so the person can still see where new messages began.
  const [marker] = useState(firstUnread ?? undefined);
  const divider = useRef<HTMLDivElement>(null);
  const [unreadAbove, showAbove] = useState(false);
  const marked = useRef<string>(undefined);
  const [visible_, setVisible] = useState(
    () => document.visibilityState === "visible" && document.hasFocus(),
  );
  const [atEnd, setAtEnd] = useState(true);
  const [now, setNow] = useState(() => Date.now() / 1000);
  const hasQuestions = rows.some((row) => row.mine && row.kind === "human" && !!row.target);
  useEffect(() => {
    if (!hasQuestions) return;
    const timer = setInterval(() => setNow(Date.now() / 1000), 5000);
    return () => clearInterval(timer);
  }, [hasQuestions]);
  const visible = visibleRows(rows);
  const last = visible.at(-1);
  // A first unread message older than the loaded history puts the divider on top.
  const markerAt = !marker
    ? -1
    : Math.max(
        0,
        visible.findIndex((m) => m.id === marker),
      );
  const opened = useRef(false);
  useLayoutEffect(() => {
    if (!pane.current) return;
    if (!opened.current && divider.current) {
      // Open at the first unread message instead of the bottom.
      opened.current = true;
      divider.current.scrollIntoView({ block: "start" });
      const box = pane.current;
      end.current = box.scrollHeight - box.scrollTop - box.clientHeight < 64;
      setAtEnd(end.current);
      showJump(!end.current);
      return;
    }
    opened.current = true;
    if (!end.current) return;
    pane.current.scrollTop = pane.current.scrollHeight;
  }, [last?.id, last?.delivered]);
  useEffect(() => {
    // The composer grows (reply banner, longer draft) and the list shrinks:
    // stay pinned to the newest message if the owner was already there.
    const box = pane.current;
    if (!box) return;
    const keep = new ResizeObserver(() => {
      if (end.current) box.scrollTop = box.scrollHeight;
    });
    keep.observe(box);
    return () => keep.disconnect();
  }, []);
  useEffect(() => {
    const update = () =>
      setVisible(document.visibilityState === "visible" && document.hasFocus());
    document.addEventListener("visibilitychange", update);
    window.addEventListener("focus", update);
    window.addEventListener("blur", update);
    return () => {
      document.removeEventListener("visibilitychange", update);
      window.removeEventListener("focus", update);
      window.removeEventListener("blur", update);
    };
  }, []);
  useEffect(() => {
    if (
      read &&
      shouldMarkRead({
        unread,
        atEnd,
        visible: visible_,
        last: last?.id,
        marked: marked.current,
      })
    ) {
      marked.current = last!.id;
      read(last!.id);
    }
  }, [read, unread, atEnd, visible_, last?.id]);
  function follow() {
    end.current = true;
    setAtEnd(true);
    showJump(false);
    if (pane.current) pane.current.scrollTop = pane.current.scrollHeight;
  }
  function firstNew() {
    divider.current?.scrollIntoView({ block: "start", behavior: "smooth" });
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
          setAtEnd(end.current);
          showAbove(
            !!divider.current &&
              divider.current.offsetTop < box.scrollTop - 8,
          );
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
              {i === markerAt && (
                <div className="date unread-divider" ref={divider}>
                  <span>New</span>
                </div>
              )}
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
                      {m.kind === "pigeon" ? <Carrier /> : initials(m.name)}
                    </span>
                  ) : (
                    <span className="gap" />
                  ))}
                <div className="speech">
                  {!grouped && (
                    <div className="attribution">
                      <strong dir="auto">{m.kind === "pigeon" ? (m.mine ? "Your Pigeon" : m.name + "’s Pigeon") : m.mine ? "You" : m.name}</strong>
                    </div>
                  )}
                  {above?.(m)}
                  <div className="bubble">
                    {receiptText(m) ? (
                      <span dir="auto">{receiptText(m)}</span>
                    ) : (
                      <ChatMarkdown text={m.text} />
                    )}
                    <small title={time(m.at, true)}>
                      {time(m.at)}
                      {m.mine &&
                        (m.delivered ? (
                          alone ? (
                            <Check aria-label="Sent" />
                          ) : (
                            <CheckCheck aria-label="Delivered" />
                          )
                        ) : (
                          <Clock3 aria-label="Pending" />
                        ))}
                    </small>
                  </div>
                  {progress && <small className="request-state">{progress}</small>}
                  {tools?.(m)}
                </div>
              </article>
            </div>
          );
        })}
      </div>
      {unreadAbove && (
        <button className="jump first-unread" onClick={firstNew}>
          <ArrowUp />
          Jump to first unread
        </button>
      )}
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
  channel,
  reply,
  clearReply,
}: {
  api: API;
  room: string;
  members: Person[];
  sent: () => void;
  // Set only on daemons with channels and replies.
  channel?: string;
  reply?: ReplyChip;
  clearReply?: () => void;
}) {
  const [draft, edit] = useState("");
  const [target, ask] = useState<string>();
  const [targetKind, setTargetKind] = useState<"human" | "pigeon">("human");
  const [busy, sending] = useState(false);
  const [failed, fail] = useState(false);
  const input = useRef<HTMLTextAreaElement>(null);
  const candidates = members.filter((m) => !m.mine && !m.guest);
  const chosen = candidates.find((m) => m.id === target);
  const emoji = useEmoji(input, draft, edit);
  const mention = usePigeonMentions(candidates, draft, (id, text, cursor, kind) => {
    ask(id);
    setTargetKind(kind);
    clearReply?.();
    edit(text);
    requestAnimationFrame(() => {
      input.current?.focus();
      input.current?.setSelectionRange(cursor, cursor);
    });
  });
  const invalid = !bodyOk(draft) || (!!target && !chosen);
  useEffect(() => {
    if (reply) {
      ask(undefined);
      input.current?.focus();
    }
  }, [reply?.id]);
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
        ...(channel ? { channel } : {}),
        ...(reply ? { reply_to: reply.id } : {}),
      });
      edit("");
      ask(undefined);
      clearReply?.();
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
      {reply && (
        <div className="target">
          <Reply />
          <span className="reply-chip">
            Replying to <strong dir="auto">{reply.name}</strong>
            {reply.snippet && (
              <>
                {": "}
                <span dir="auto">{reply.snippet}</span>
              </>
            )}
          </span>
          <button aria-label="Cancel reply" onClick={() => clearReply?.()}>
            <X />
          </button>
        </div>
      )}
      {target && (
        <div className="target">
          {targetKind === "human" ? <AtSign /> : <Carrier />}
          {chosen
            ? targetKind === "human" ? "Mention @" + chosen.name + " and ask their Pigeon" : "Ask @" + chosen.name + "’s Pigeon"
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
            } else if (e.key === "Escape") {
              ask(undefined);
              clearReply?.();
            }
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
