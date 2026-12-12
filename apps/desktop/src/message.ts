export function bodyOk(s: string) {
  return (
    !!s.trim() &&
    s.length <= 4096 &&
    s.split("\n", 17).length <= 16 &&
    !/[\x00-\x09\x0b-\x1f\x7f-\x9f\u061c\u200e\u200f\u2028-\u202e\u2066-\u2069\ud800-\udfff]/u.test(
      s,
    ) &&
    new TextEncoder().encode(s).length <= 4096
  );
}
