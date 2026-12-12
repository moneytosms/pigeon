import { from64, to64 } from "./room-api.ts";

const ecdh = { name: "ECDH", namedCurve: "P-256" };
const signing = { name: "ECDSA", namedCurve: "P-256" };
export const signature = { name: "ECDSA", hash: "SHA-256" };
function ensure(value: unknown): asserts value {
  if (!value) throw Error("Room verification failed");
}

export async function identity() {
  const dh = await crypto.subtle.generateKey(ecdh, false, ["deriveBits"]);
  const sign = await crypto.subtle.generateKey(signing, false, ["sign", "verify"]);
  const publicBytes = new Uint8Array(130);
  publicBytes.set(new Uint8Array(await crypto.subtle.exportKey("raw", dh.publicKey)));
  publicBytes.set(new Uint8Array(await crypto.subtle.exportKey("raw", sign.publicKey)), 65);
  return { key: to64(publicBytes), dh: dh.privateKey, sign: sign.privateKey };
}
export async function peerKeys(key: string) {
  const bytes = from64(key);
  ensure(bytes.length === 130);
  const dh = await crypto.subtle.importKey("raw", bytes.slice(0, 65), ecdh, false, []);
  const sign = await crypto.subtle.importKey("raw", bytes.slice(65), signing, false, ["verify"]);
  const fingerprint = new Uint8Array(await crypto.subtle.digest("SHA-256", bytes));
  const pin = Array.from(fingerprint, b => b.toString(16).padStart(2, "0")).join("");
  return { dh, sign, pin, fingerprint: to64(fingerprint) };
}
