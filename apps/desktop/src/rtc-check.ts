// A one-shot offer/answer for exactly one reliable application stream.
// Pin the description *before* giving it to the browser's DTLS verifier.
export function fingerprint(sdp: string): string {
  if (sdp.length > 16384 || /[^\x20-\x7e\r\n]/.test(sdp)) throw Error();
  const lines = sdp.replace(/\r\n$/, "").split("\r\n");
  if (lines.length > 128 || lines.some((l) => !/^[a-z]=[ -~]{1,1024}$/.test(l)))
    throw Error();
  const media = lines.filter((l) => l.startsWith("m="));
  const fp = lines.filter((l) => /^a=\s*fingerprint/i.test(l));
  if (
    media.length !== 1 ||
    !/^m=application [1-9]\d{0,4} UDP\/DTLS\/SCTP webrtc-datachannel$/.test(
      media[0],
    ) ||
    fp.length !== 1 ||
    lines.filter((l) => /^a=candidate:/i.test(l)).length > 32
  )
    throw Error();
  const match =
    /^a=fingerprint:sha-256 ((?:[a-fA-F0-9]{2}:){31}[a-fA-F0-9]{2})$/.exec(
      fp[0],
    );
  if (!match) throw Error();
  return match[1].replaceAll(":", "").toLowerCase();
}

export function pinBytes(hex: string): Uint8Array<ArrayBuffer> {
  if (!/^[a-f0-9]{64}$/.test(hex)) throw Error();
  return Uint8Array.from(hex.match(/../g)!, (pair) => parseInt(pair, 16));
}

// Network hints are visible to the approved peer. This is a policy on
// signaled candidates, not a firewall: the browser resolves local mDNS.
function privateHost(address: string) {
  if (/^[a-f0-9]{8}-(?:[a-f0-9]{4}-){3}[a-f0-9]{12}\.local$/i.test(address))
    return true;
  const parts = address.split(".");
  if (
    parts.length !== 4 ||
    !parts.every((n) => /^(0|[1-9]\d{0,2})$/.test(n) && Number(n) <= 255)
  )
    return false;
  const [a, b] = parts.map(Number);
  return (
    a === 127 ||
    a === 10 ||
    (a === 172 && b >= 16 && b <= 31) ||
    (a === 192 && b === 168)
  );
}

function permitted(line: string) {
  const match =
    /^a=candidate:[A-Za-z0-9+/]{1,32} 1 (?:udp|UDP) \d{1,10} (\S+) ([1-9]\d{0,4}) typ host(?: (?:generation|network-id|network-cost) \d{1,10}| ufrag [A-Za-z0-9+/]{1,256})*$/.exec(
      line,
    );
  return match !== null && privateHost(match[1]) && Number(match[2]) <= 65535;
}

// Send only local UDP candidates. Reject instead of silently rewriting any
// unexpected incoming description. No ICE restart or trickled candidates.
export function localDescription(sdp: string) {
  fingerprint(sdp);
  return sdp
    .split("\r\n")
    .filter((l) => !/^a=\s*candidate/i.test(l) || permitted(l))
    .map((l) => (l.startsWith("c=") ? "c=IN IP4 0.0.0.0" : l))
    .join("\r\n");
}

export function checkRemote(sdp: string, pin: string) {
  if (
    fingerprint(sdp) !== pin ||
    sdp !== localDescription(sdp) ||
    !sdp.split("\r\n").some(permitted)
  )
    throw Error();
}
