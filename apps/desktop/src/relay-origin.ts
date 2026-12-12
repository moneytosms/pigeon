// One trusted build-time destination, never a query, fragment or invite field.
// Require an exact canonical ASCII origin, also safe to use as a CSP source.
const loopback = /^http:\/\/127\.0\.0\.1:[1-9]\d{0,4}$/;
export function validRelayOrigin(
  value: unknown,
  appOrigin?: string,
  localCompanion = false,
): value is string {
  if (appOrigin && localCompanion && !loopback.test(appOrigin)) return false;
  if (typeof value !== "string" || value.length > 300 || value === appOrigin) return false;
  try {
    const url = new URL(value);
    if (value !== url.origin || url.port === "0") return false;
    if (loopback.test(value)) {
      return appOrigin === undefined || loopback.test(appOrigin);
    }
    return /^https:\/\/[a-z0-9.-]+(:\d{1,5})?$/.test(value) &&
      url.hostname.split(".").every(s => /^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$/.test(s)) &&
      (appOrigin === undefined || appOrigin.startsWith("https://") ||
        (localCompanion && loopback.test(appOrigin)));
  } catch {
    return false;
  }
}
