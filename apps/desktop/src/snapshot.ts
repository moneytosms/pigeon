// No commands or filesystem access. Even native startup data is untrusted.
export type Snapshot = {
  version: 1;
  channel: string;
  expires: number;
  messages: string[];
};

export function decodeSnapshot(input: unknown, now: number): Snapshot | null {
  if (typeof input !== "string" || input.length > 2_800_000) return null;
  try {
    const raw = Uint8Array.from(atob(input), (c) => c.charCodeAt(0));
    const data = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(raw));
    if (
      !data ||
      typeof data !== "object" ||
      Object.keys(data).sort().join("/") !== "channel/expires/messages/version" ||
      data.version !== 1 ||
      !["general", "frontend", "backend", "integration"].includes(data.channel) ||
      !Number.isSafeInteger(data.expires) ||
      data.expires <= now ||
      data.expires - now > 3600 ||
      !Array.isArray(data.messages) ||
      data.messages.length > 50
    )
      return null;
    let total = 0;
    const encoder = new TextEncoder();
    for (const row of data.messages) {
      if (typeof row !== "string" || !row.trim() || row.includes("\0"))
        return null;
      const size = encoder.encode(row).length;
      total += size;
      if (size > 32_768 || total > 262_144) return null;
    }
    return data;
  } catch {
    return null;
  }
}

export function takeSnapshot(): Snapshot | null | undefined {
  const host = window as Window & { __PIGEON_SNAPSHOT__?: unknown };
  if (!Object.hasOwn(host, "__PIGEON_SNAPSHOT__")) return undefined;
  const data = host.__PIGEON_SNAPSHOT__;
  Reflect.deleteProperty(host, "__PIGEON_SNAPSHOT__");
  return decodeSnapshot(data, Math.floor(Date.now() / 1000));
}
