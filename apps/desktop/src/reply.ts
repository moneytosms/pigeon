// Replies between people. A reply carries only the parent's ID; the quote
// shown above it is looked up locally and is plain text.
import type { Message } from "./view-api.ts";

export type ReplyChip = { id: string; name: string; snippet: string };

// The first line of a message, shortened for a one-line quote.
export function snippet(text: string, max = 80): string {
  const line = text.split("\n").find((l) => l.trim()) ?? "";
  const clean = line.trim().replace(/\s+/g, " ");
  const chars = Array.from(clean);
  return chars.length <= max ? clean : chars.slice(0, max - 1).join("") + "…";
}

// Only delivered messages people or pigeons wrote can be answered; receipts
// are private and local notes are never shared.
export function canReply(row: Message, room: string) {
  return (
    room !== "local" &&
    row.room === room &&
    row.delivered &&
    /^[0-9a-f]{32}$/.test(row.id) &&
    (row.kind === "human" || row.kind === "pigeon")
  );
}

export function replyChip(row: Message): ReplyChip {
  return { id: row.id, name: row.mine ? "yourself" : row.name, snippet: snippet(row.text) };
}

// What a person's reply answers: the parent if this device holds it.
export function replyParent(row: Message, rows: Message[]) {
  if (row.kind !== "human" || !row.reply_to) return;
  const parent = rows.find((r) => r.id === row.reply_to && r.kind !== "ask_status");
  return {
    name: parent ? (parent.mine ? "You" : parent.name) : undefined,
    snippet: parent ? snippet(parent.text) : "an earlier message",
  };
}
