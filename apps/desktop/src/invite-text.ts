// Read an invite out of text as people paste it, and name new rooms. Pure, so
// the join and new-room sheets stay one step and the rules are tested once.

const PAGE = "https://moneytosms.github.io/pigeon/guest/#";

/** True when pasted text holds a Pigeon invite link. */
export function looksLikeInvite(text: string): boolean {
  return inviteIn(text) !== "";
}

/**
 * The invite link inside pasted text: wrapped by a chat app, quoted, in
 * angle brackets, followed by punctuation, or the code after `#` alone.
 * A link to any other page gives "". The daemon still checks the result.
 */
export function inviteIn(text: string): string {
  const at = text.indexOf(PAGE);
  let rest: string;
  if (at >= 0) rest = text.slice(at + PAGE.length);
  else if (text.includes("://")) return "";
  else rest = text.trim().replace(/^#+/, "");
  const code = /^[A-Za-z0-9_-]*/.exec(rest.replace(/\s+/g, ""))![0];
  return code.length >= 40 ? PAGE + code : "";
}

/** "Mira’s room" for a new room, or "" when the name would be too long. */
export function defaultRoomName(owner: string): string {
  const name = `${owner.trim()}'s room`;
  return owner.trim() && [...name].length <= 40 ? name : "";
}
