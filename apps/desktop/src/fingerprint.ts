// A short, readable form of a device key, so a joiner can compare the host
// they are waiting on with what the host sees on their own screen.
const KEY = /^[0-9a-f]{64}$/;

export function fingerprint(key: string | undefined, length = 16): string {
  if (!key || !KEY.test(key)) return "";
  return (
    key
      .slice(0, length)
      .toUpperCase()
      .match(/.{1,4}/g)
      ?.join(" ") ?? ""
  );
}

export type InviteFacts = { room: string; host: string; expires?: number };

// Reads the public facts an invite link states about itself. It grants
// nothing: the daemon parses and checks the link again when joining.
export function inviteFacts(link: string): InviteFacts | undefined {
  const text = link.trim();
  if (text.length > 768) return;
  const hash = text.indexOf("#");
  const body = hash < 0 ? "" : text.slice(hash + 1);
  if (!/^[A-Za-z0-9_-]+$/.test(body)) return;
  try {
    const json = atob(body.replaceAll("-", "+").replaceAll("_", "/"));
    const value: unknown = JSON.parse(json);
    if (!value || typeof value !== "object" || Array.isArray(value)) return;
    const { room, host, expires } = value as Record<string, unknown>;
    if (typeof room !== "string" || !/^[0-9a-f]{32}$/.test(room)) return;
    if (typeof host !== "string" || !KEY.test(host)) return;
    if (
      expires !== undefined &&
      (typeof expires !== "number" || !Number.isSafeInteger(expires) || expires <= 0)
    )
      return;
    return expires === undefined ? { room, host } : { room, host, expires };
  } catch {
    return;
  }
}

// The daemon names a room "Joining…" until the host shares the real name.
export function knownRoomName(name: string): string | undefined {
  return name && name !== "Joining…" ? name : undefined;
}
