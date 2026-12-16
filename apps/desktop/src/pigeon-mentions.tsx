import {
  useLayoutEffect,
  useState,
  type ChangeEvent,
  type KeyboardEvent,
} from "react";
import { Carrier } from "./carrier.tsx";
import { initials, type Person } from "./view-api.ts";

type Member = Person;
type Kind = "human" | "pigeon";

function status(member: Member, kind: Kind) {
  if (member.online === false) return "Offline";
  if (kind === "pigeon")
    return member.presence
      ? member.presence.working
        ? "Working"
        : "Ready"
      : "Status unavailable";
  return (
    [
      member.presence?.mode === "dnd"
        ? "Do not disturb"
        : member.presence?.mode === "auto"
          ? "Auto"
          : "",
      member.presence?.status,
    ]
      .filter(Boolean)
      .join(" · ") || member.id.slice(0, 8)
  );
}

// Only keyboard edits can open this menu. The text itself is never a routing
// instruction: accepting a specific menu row binds the full verified key.
export function usePigeonMentions(
  members: Member[] | undefined,
  draft: string,
  select: (target: string, text: string, cursor: number, kind: Kind) => void,
) {
  const scope = members?.map((m) => m.id).join(".");
  const [anchor, show] = useState<{
    draft: string;
    start: number;
    end: number;
    scope: string;
  }>();
  const [index, highlight] = useState(0);
  const current =
    anchor && anchor.scope === scope && anchor.draft === draft
      ? anchor
      : undefined;
  const options =
    current && members
      ? members
          .filter((m) =>
            m.name.toLowerCase().startsWith(
              draft
                .slice(current.start + 1, current.end)
                .normalize("NFC")
                .toLowerCase(),
            ),
          )
          .flatMap((member) => [
            { member, kind: "human" as const },
            { member, kind: "pigeon" as const },
          ])
      : [];
  const active = options.length > 0 && index < options.length;
  const close = () => show(undefined);
  useLayoutEffect(() => {
    if (active)
      document
        .getElementById("teammate-" + index)
        ?.scrollIntoView({ block: "nearest" });
  }, [index, active]);

  function change(e: ChangeEvent<HTMLTextAreaElement>) {
    close();
    const event = e.nativeEvent as InputEvent;
    if (
      !scope ||
      event.isComposing ||
      event.inputType !== "insertText" ||
      event.data?.length !== 1
    )
      return;
    const { value, selectionStart: end } = e.currentTarget;
    const before = value.slice(0, end);
    const match = /(?:^|\s)(@[\p{L}\p{M}\p{N}._'-]{0,32})$/u.exec(before);
    if (
      !match ||
      /[^\s]/.test(value[end] ?? "") ||
      /(^|\n)\s*>[^\n]*$|`/.test(before)
    )
      return;
    highlight(0);
    show({ draft: value, start: end - match[1].length, end, scope });
  }
  function choose(option: (typeof options)[number]) {
    if (!current) return;
    const prefix = draft.slice(0, current.start);
    const suffix = draft.slice(current.end);
    select(option.member.id, prefix + suffix, prefix.length, option.kind);
    close();
  }
  function key(e: KeyboardEvent<HTMLTextAreaElement>) {
    if (!active) return false;
    if (e.shiftKey || e.ctrlKey || e.metaKey || e.altKey) {
      close();
      return false;
    }
    if (e.key === "Escape") close();
    else if (e.key === "ArrowUp" || e.key === "ArrowDown")
      highlight(
        (index + (e.key === "ArrowUp" ? -1 : 1) + options.length) %
          options.length,
      );
    else if (e.key === "Enter" || e.key === "Tab") choose(options[index]);
    else {
      close();
      return false;
    }
    e.preventDefault();
    e.stopPropagation();
    return true;
  }
  const menu = active && (
    <div
      role="listbox"
      className="suggest"
      aria-label="Teammates"
      id="teammates"
    >
      {options.map((option, i) => (
        <button
          key={option.member.id + option.kind}
          type="button"
          tabIndex={-1}
          role="option"
          id={"teammate-" + i}
          aria-selected={i === index}
          onMouseDown={(e) => e.preventDefault()}
          onClick={() => choose(option)}
        >
          {option.kind === "human" ? (
            <span className="badge">{initials(option.member.name)}</span>
          ) : (
            <Carrier />
          )}
          @{option.member.name}
          {option.kind === "pigeon" && "’s Pigeon"} ·{" "}
          {status(option.member, option.kind)}
        </button>
      ))}
    </div>
  );
  return {
    menu,
    change,
    key,
    close,
    controls: active ? "teammates" : undefined,
    selected: active ? "teammate-" + index : undefined,
  };
}
