// Pure helpers for the search panel. The daemon does the matching; these only
// decide when to ask and which parts of a result to highlight.
export const MAX_QUERY = 200;
export const MAX_TERMS = 8;

export type Hit = {
  id: string;
  room: string;
  room_name: string;
  name: string;
  text: string;
  at: number;
  mine: boolean;
};

/** Lowercase words the daemon would accept, or null when it would refuse. */
export function queryTerms(query: string): string[] | null {
  if ([...query].length > MAX_QUERY) return null;
  // eslint-disable-next-line no-control-regex
  if (/[\u0000-\u001f\u007f-\u009f]/.test(query)) return null;
  const words = query.trim().split(/\s+/).filter(Boolean);
  if (!words.length || words.length > MAX_TERMS) return null;
  return words.map((w) => w.toLowerCase());
}

export type Segment = { text: string; hit: boolean };

/** Split text into plain and matched parts, case-insensitively. */
export function highlight(text: string, terms: string[]): Segment[] {
  const lower = text.toLowerCase();
  // Only mark ranges when lowercasing kept the length, so offsets line up.
  if (lower.length !== text.length || !terms.length)
    return [{ text, hit: false }];
  const marked = new Array<boolean>(text.length).fill(false);
  for (const term of terms) {
    if (!term) continue;
    let from = 0;
    for (;;) {
      const at = lower.indexOf(term, from);
      if (at < 0) break;
      marked.fill(true, at, at + term.length);
      from = at + term.length;
    }
  }
  const out: Segment[] = [];
  for (let i = 0; i < text.length; ) {
    let j = i;
    while (j < text.length && marked[j] === marked[i]) j++;
    out.push({ text: text.slice(i, j), hit: marked[i] });
    i = j;
  }
  return out;
}

/** A short excerpt around the first match so long messages stay readable. */
export function excerpt(text: string, terms: string[], width = 160): string {
  if (text.length <= width) return text;
  const lower = text.toLowerCase();
  const first = Math.min(
    ...terms.map((t) => lower.indexOf(t)).filter((i) => i >= 0),
  );
  const start = Number.isFinite(first) ? Math.max(0, first - 40) : 0;
  const end = Math.min(text.length, start + width);
  return (start > 0 ? "…" : "") + text.slice(start, end) + (end < text.length ? "…" : "");
}

/** True for Ctrl+F, or Cmd+F on macOS, with no other modifier. */
export function isFindShortcut(e: {
  key: string;
  ctrlKey: boolean;
  metaKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
}): boolean {
  return (
    e.key.toLowerCase() === "f" &&
    e.ctrlKey !== e.metaKey &&
    !e.altKey &&
    !e.shiftKey
  );
}
