// Per-message extras from newer daemons: the quote a reply answers, a pin
// mark, and Reply / Pin buttons. Everything renders as plain text.
import { Pin, PinOff, Reply } from "lucide-react";
import { pinned, type Channel } from "./channels.ts";
import { canReply, replyChip, replyParent, type ReplyChip } from "./reply.ts";
import type { Message } from "./view-api.ts";
import { IconButton } from "./ui/components.tsx";

export function messageExtras({
  rows,
  room,
  channel,
  replies,
  owner,
  topics,
  onReply,
  onPin,
}: {
  rows: Message[];
  room: string;
  channel?: Channel;
  replies: boolean;
  owner: boolean;
  topics: boolean;
  onReply: (chip: ReplyChip) => void;
  onPin: (message: string, pin: boolean) => void;
}) {
  const open = !channel?.archived;
  const above = (m: Message) => {
    const parent = replyParent(m, rows);
    const isPinned = topics && pinned(channel, m.id);
    if (!parent && !isPinned) return null;
    return (
      <div className="above">
        {isPinned && (
          <span className="pin-mark">
            <Pin aria-hidden="true" />
            Pinned
          </span>
        )}
        {parent && (
          <span className="quote">
            <Reply aria-hidden="true" />
            <span className="sr-only">In reply to </span>
            {parent.name && <strong dir="auto">{parent.name}</strong>}
            <span dir="auto">{parent.snippet}</span>
          </span>
        )}
      </div>
    );
  };
  const tools = (m: Message) => {
    const reply = replies && open && canReply(m, room);
    const pin = topics && owner && open && canReply(m, room);
    if (!reply && !pin) return null;
    const isPinned = pinned(channel, m.id);
    const who = m.mine ? "your message" : m.name + "’s message";
    return (
      <div className="tools">
        {reply && (
          <IconButton
            aria-label={"Reply to " + who}
            title="Reply"
            icon={<Reply />}
            onClick={() => onReply(replyChip(m))}
          />
        )}
        {pin && (
          <IconButton
            aria-label={(isPinned ? "Unpin " : "Pin ") + who}
            title={isPinned ? "Unpin" : "Pin"}
            icon={isPinned ? <PinOff /> : <Pin />}
            onClick={() => onPin(m.id, !isPinned)}
          />
        )}
      </div>
    );
  };
  return { above, tools };
}
