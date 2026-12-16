import { useEffect, useRef } from "react";

// Keyboard shortcuts for the owner workspace. None of them sends, approves,
// declines or removes anything: they only move between rooms, open sheets
// and focus the composer.
export type ShortcutAction =
  | "previous-room"
  | "next-room"
  | "requests"
  | "new-room"
  | "join-room"
  | "focus-composer"
  | "help"
  | "sidebar"
  | "terminal"
  | "settings";

export type KeyLike = {
  key: string;
  code?: string;
  altKey: boolean;
  ctrlKey: boolean;
  metaKey: boolean;
  shiftKey: boolean;
  isComposing?: boolean;
  keyCode?: number;
  defaultPrevented?: boolean;
  target?: unknown;
};

export const SHORTCUTS: { keys: string[]; label: string }[] = [
  { keys: ["Alt", "B"], label: "Toggle sidebar" },
  { keys: ["Alt", "↑"], label: "Previous room" },
  { keys: ["Alt", "↓"], label: "Next room" },
  { keys: ["Alt", "R"], label: "Open Requests" },
  { keys: ["Alt", "N"], label: "New room" },
  { keys: ["Alt", "J"], label: "Join a room" },
  { keys: ["/"], label: "Write a message" },
  { keys: ["?"], label: "Open Help" },
  { keys: ["F1"], label: "Open Help" },
  { keys: ["⌘", ","], label: "Open Settings" },
  { keys: ["Esc"], label: "Close a sheet" },
];

const letters: Record<string, ShortcutAction> = {
  b: "sidebar",
  r: "requests",
  n: "new-room",
  j: "join-room",
};

function typing(target: unknown) {
  if (!target || typeof target !== "object") return "";
  const el = target as { tagName?: unknown; isContentEditable?: unknown };
  if (el.isContentEditable === true) return "editable";
  const tag = typeof el.tagName === "string" ? el.tagName.toUpperCase() : "";
  return tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT" ? tag : "";
}

// Returns the action for a key event, or undefined when it isn't a shortcut
// here. Nothing fires while a dialog is open, during IME composition, after
// another handler took the key (like the @ picker) or with Ctrl or Meta held.
export function shortcutFor(
  e: KeyLike,
  { dialogOpen = false, native = false }: { dialogOpen?: boolean; native?: boolean } = {},
): ShortcutAction | undefined {
  if (e.defaultPrevented || dialogOpen || e.isComposing || e.keyCode === 229) return;
  if (e.ctrlKey && !e.metaKey && !e.altKey && !e.shiftKey && e.code === "Backquote" &&
      native) return "terminal";
  if ((e.ctrlKey || e.metaKey) && e.key === ",") return "settings";
  if (e.ctrlKey || e.metaKey) return;

  const field = typing(e.target);
  if (e.altKey) {
    if (e.shiftKey) return;
    // Alt+arrows switch rooms from the composer too, but not in a select,
    // where they open the list.
    if (e.key === "ArrowUp" || e.key === "ArrowDown") {
      if (field === "SELECT") return;
      return e.key === "ArrowUp" ? "previous-room" : "next-room";
    }
    const letter = /^Key([A-Z])$/.exec(e.code ?? "")?.[1]?.toLowerCase();
    const action = letter && letters[letter];
    if (!action) return;
    // In a text field, Option+letter on a Mac types a character, so only
    // take the key when it still reads as the plain letter.
    if (field && e.key.toLowerCase() !== letter) return;
    return action;
  }
  if (field) return;
  if (e.key === "F1" && !e.shiftKey) return "help";
  if (e.key === "?") return "help";
  if (e.key === "/" && !e.shiftKey) return "focus-composer";
}

// Moves through the list and wraps around at either end.
export function stepRoom(ids: string[], current: string, delta: 1 | -1) {
  if (!ids.length) return current;
  const at = ids.indexOf(current);
  if (at < 0) return ids[0];
  return ids[(at + delta + ids.length) % ids.length];
}

export function focusComposer() {
  const box = document.querySelector<HTMLTextAreaElement>(
    'textarea[aria-label="Message"]',
  );
  if (!box) return false;
  box.focus();
  return true;
}

export function useShortcuts(run: (action: ShortcutAction) => void, native = false) {
  const latest = useRef(run);
  latest.current = run;
  useEffect(() => {
    function listen(e: KeyboardEvent) {
      const action = shortcutFor(e, {
        native,
        dialogOpen: !!document.querySelector("dialog[open]"),
      });
      if (!action) return;
      e.preventDefault();
      latest.current(action);
    }
    window.addEventListener("keydown", listen);
    return () => window.removeEventListener("keydown", listen);
  }, [native]);
}
