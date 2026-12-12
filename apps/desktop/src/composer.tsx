import { useLayoutEffect, useRef, useState } from "react";
import { useEmoji } from "./emoji.tsx";
import { AtSign, SendHorizontal, X } from "lucide-react";
import {
  allowed,
  choose,
  edit,
  query,
  type Draft,
  type Person,
} from "./model.ts";

type Props = {
  name: string;
  members: Person[];
  draft: Draft;
  update: (draft: Draft) => void;
  send: () => void;
  reply?: string;
  enter: boolean;
};
export function Composer({
  name,
  members,
  draft,
  update,
  send,
  reply,
  enter,
}: Props) {
  const field = useRef<HTMLTextAreaElement>(null);
  // React writes the new controlled value during commit. Position the caret
  // before the next keystroke, never in a later animation frame.
  const pending = useRef<{ body: string; position: number } | null>(null);
  useLayoutEffect(() => {
    const target = pending.current;
    pending.current = null;
    const el = field.current;
    if (!target || !el || target.body !== el.value) return;
    el.focus();
    el.setSelectionRange(target.position, target.position);
  });

  const [index, setIndex] = useState(0);
  const [caret, setCaret] = useState(-1);
  const emoji = useEmoji(field, draft.body, (body, start, end) => {
    update(edit(draft, body, start, end));
    setCaret(-1);
  });
  const term = caret < 0 ? undefined : query(draft.body, caret);
  const options =
    term === undefined
      ? []
      : members.filter((p) =>
          p.name.toLowerCase().startsWith(term.toLowerCase()),
        );
  function select(p: Person) {
    const result = choose(draft, p, caret);
    const next = caret + result.body.length - draft.body.length;
    pending.current = { body: result.body, position: next };
    update(result);
    setCaret(-1);
  }
  function mention() {
    const el = field.current!;
    const start = el.selectionStart,
      end = el.selectionEnd;
    const prefix = draft.body.slice(0, start);
    const addition = prefix + (/\S$/.test(prefix) ? " @" : "@");
    const result = edit(draft, addition + draft.body.slice(end), start, end);
    pending.current = { body: result.body, position: addition.length };
    update(result);
    setCaret(addition.length);
    setIndex(0);
  }
  return (
    <div className="composer">
      {reply && (
        <div className="reply">
          <span>Replying to {reply}</span>
          <button
            aria-label="Cancel reply"
            onClick={() => update({ ...draft, replyTo: undefined })}
          >
            <X />
          </button>
        </div>
      )}
      {emoji.menu}
      {!!options.length && (
        <div
          id="people"
          role="listbox"
          aria-label="Mention a teammate"
          className="suggest"
        >
          {options.map((p, i) => (
            <button
              key={p.id}
              role="option"
              id={"option-" + i}
              aria-selected={index === i}
              onMouseDown={(e) => e.preventDefault()}
              onClick={() => select(p)}
            >
              {p.name}
            </button>
          ))}
        </div>
      )}
      <div className="entry">
        <button
          onClick={mention}
          title="Mention a teammate"
          aria-label="Mention a teammate"
        >
          <AtSign />
        </button>
        <textarea
          id="draft"
          ref={field}
          rows={2}
          aria-label={"Message #" + name}
          placeholder={"Message #" + name}
          aria-autocomplete="list"
          aria-controls={options.length ? "people" : emoji.controls}
          aria-activedescendant={
            options.length ? "option-" + index : emoji.selected
          }
          spellCheck={false}
          autoComplete="off"
          value={draft.body}
          onChange={(e) => {
            if (emoji.change(e)) return;
            const el = e.currentTarget,
              evt = e.nativeEvent as InputEvent;
            // Conservatively drop tokens on ambiguous changes, including undo and paste.
            const delta = el.value.length - draft.body.length;
            const start = el.selectionStart - Math.max(0, delta);
            const end = start - Math.min(0, delta);
            const change = edit(draft, el.value, start, end);
            update(
              evt.inputType === "insertText" ||
                evt.inputType?.startsWith("delete") ||
                evt.inputType === "insertLineBreak"
                ? change
                : { ...change, mentions: [] },
            );
            setIndex(0);
            setCaret(evt.inputType === "insertText" ? el.selectionStart : -1);
          }}
          onClick={() => {
            setCaret(-1);
            emoji.close();
          }}
          onBlur={() => {
            setCaret(-1);
            emoji.close();
          }}
          onKeyDown={(e) => {
            if (e.nativeEvent.isComposing || e.keyCode === 229 || emoji.key(e))
              return;
            if (e.key === "Enter" && e.shiftKey) {
              setCaret(-1);
              return;
            }
            if (e.key === "Escape") {
              if (options.length) {
                e.stopPropagation();
                setCaret(-1);
              } else if (reply) {
                e.stopPropagation();
                update({ ...draft, replyTo: undefined });
              }
            }
            if (options.length) {
              if (e.key === "ArrowDown" || e.key === "ArrowUp") {
                e.preventDefault();
                setIndex(
                  (index + (e.key === "ArrowUp" ? -1 : 1) + options.length) %
                    options.length,
                );
                return;
              }
              if (e.key === "Enter") {
                e.preventDefault();
                select(options[index]);
                return;
              }
              if (["ArrowRight", "ArrowLeft", "Home", "End"].includes(e.key))
                setCaret(-1);
            }
            if (
              e.key === "Enter" &&
              !e.shiftKey &&
              (enter || e.metaKey || e.ctrlKey)
            ) {
              e.preventDefault();
              send();
            }
          }}
        />
        <button
          className="send"
          aria-label="Send locally"
          title="Send locally"
          disabled={!allowed(draft.body)}
          onClick={send}
        >
          <SendHorizontal />
        </button>
      </div>
      <small>
        {draft.body.trim() && !allowed(draft.body)
          ? "Message too long. Maximum 32 KiB."
          : import.meta.env.MODE === "browser"
            ? "Browser demo · No peers or agents. Reload to reset."
            : "Local demo · Messages stay in this tab until reload."}
      </small>
    </div>
  );
}
