// One trusted build-time destination, never a query, fragment or invite field.
// Require an exact canonical ASCII origin, also safe to use as a CSP source.
export function validRelayOrigin(value: unknown, appOrigin?: string): value is string {
  if (typeof value !== "string" || value.length > 300 || value === appOrigin) return false;
  try {
    const url = new URL(value);
    if (value !== url.origin || url.port === "0") return false;
    if (/^http:\/\/127\.0\.0\.1:\d{1,5}$/.test(value)) {
      return appOrigin === undefined || /^http:\/\/127\.0\.0\.1:\d{1,5}$/.test(appOrigin);
    }
    return /^https:\/\/[a-z0-9.-]+(:\d{1,5})?$/.test(value) &&
      url.hostname.split(".").every(s => /^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$/.test(s)) &&
      (appOrigin === undefined || appOrigin.startsWith("https://"));
  } catch {
    return false;
  }
}
