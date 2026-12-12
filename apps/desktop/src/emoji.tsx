import {
  useLayoutEffect,
  useRef,
  useState,
  type ChangeEvent,
  type KeyboardEvent,
  type RefObject,
} from "react";

// Text only. No lookup service, external images, or replacements at render time.
const aliases = [
  ["wave", "👋"],
  ["thumbsup", "👍"],
  ["smile", "😄"],
  ["heart", "❤️"],
  ["eyes", "👀"],
  ["rocket", "🚀"],
  ["fire", "🔥"],
  ["check", "✅"],
  ["clap", "👏"],
  ["thinking", "🤔"],
  ["laugh", "😂"],
  ["party", "🎉"],
  ["pray", "🙏"],
  ["sparkles", "✨"],
  ["pigeon", "🕊️"],
  ["thumbsdown", "👎"],
] as const;

function token(text: string, end: number) {
  const before = text.slice(0, end),
    line = before.slice(before.lastIndexOf("\n") + 1);
  if (
    /^(?: {4}|\s*>)/.test(line) ||
    /[`]/.test(line) ||
    before.split(/^ {0,3}(?:```|~~~)/m).length % 2 === 0 ||
    /[a-z0-9_:]/i.test(text[end] ?? "")
  )
    return;
  const match = line.match(/(?:^|\s):([a-z]{1,16})(:?)$/i);
  if (!match) return;
  return {
    name: match[1].toLowerCase(),
    closed: !!match[2],
    start: end - match[1].length - match[2].length - 1,
    end,
  };
}

export function useEmoji(
  field: RefObject<HTMLTextAreaElement | null>,
  body: string,
  replace: (next: string, start: number, end: number) => void,
) {
  const [anchor, show] = useState<{ text: string; end: number } | null>(null);
  const [index, highlight] = useState(0);
  const cursor = useRef<number | null>(null);
  const current = anchor?.text === body ? token(body, anchor.end) : undefined;
  const options = current
    ? aliases.filter(([key]) => key.startsWith(current.name))
    : [];
  const active = options.length > 0;
  const close = () => show(null);
  useLayoutEffect(() => {
    if (cursor.current !== null) {
      field.current?.focus();
      field.current?.setSelectionRange(cursor.current, cursor.current);
      cursor.current = null;
    }
    if (active)
      document
        .getElementById("emoji-" + index)
        ?.scrollIntoView({ block: "nearest" });
  }, [body, index, active, field]);
  function pick(emoji: string) {
    if (!current) return;
    const { start, end } = current;
    replace(body.slice(0, start) + emoji + body.slice(end), start, end);
    cursor.current = start + emoji.length;
    close();
  }
  function change(e: ChangeEvent<HTMLTextAreaElement>) {
    const event = e.nativeEvent as InputEvent;
    const { value, selectionStart: end } = e.currentTarget;
    close();
    if (
      event.isComposing ||
      event.inputType !== "insertText" ||
      event.data?.length !== 1
    )
      return false;
    const hit = token(value, end);
    if (!hit) return false;
    if (hit.closed) {
      const item = aliases.find(([name]) => name === hit.name);
      if (
        item &&
        event.data === ":" &&
        body === value.slice(0, end - 1) + value.slice(end)
      ) {
        replace(
          value.slice(0, hit.start) + item[1] + value.slice(end),
          hit.start,
          end - 1,
        );
        cursor.current = hit.start + item[1].length;
        return true;
      }
      return false;
    }
    highlight(0);
    show({ text: value, end });
    return false;
  }
  function key(e: KeyboardEvent<HTMLTextAreaElement>) {
    if (!active) return false;
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      close();
      return true;
    }
    if (e.shiftKey || e.ctrlKey || e.altKey || e.metaKey) {
      close();
      return false;
    }
    if (e.key === "ArrowUp" || e.key === "ArrowDown") {
      e.preventDefault();
      highlight(
        (index + (e.key === "ArrowUp" ? -1 : 1) + options.length) %
          options.length,
      );
      return true;
    }
    if (e.key === "Enter") {
      e.preventDefault();
      pick(options[index][1]);
      return true;
    }
    if (["ArrowLeft", "ArrowRight", "Home", "End", "Tab"].includes(e.key))
      close();
    return false;
  }
  const menu = active && (
    <div className="suggest" id="emojis" role="listbox" aria-label="Emoji">
      {options.map(([name, glyph], i) => (
        <button
          type="button"
          tabIndex={-1}
          role="option"
          aria-selected={index === i}
          key={name}
          id={"emoji-" + i}
          onMouseDown={(e) => e.preventDefault()}
          onClick={() => pick(glyph)}
        >
          <span aria-hidden="true">{glyph}</span>:{name}:
        </button>
      ))}
    </div>
  );
  return {
    menu,
    change,
    key,
    close,
    controls: active ? "emojis" : undefined,
    selected: active ? "emoji-" + index : undefined,
  };
}
