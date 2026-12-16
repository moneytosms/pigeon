const SAFE_PROTOCOLS = new Set(["http:", "https:", "mailto:"]);

export function safeMarkdownUrl(value) {
  if (!value || /[\\\u0000-\u001f\u007f]/.test(value)) return "";
  const url = value.trim();
  if (/^[a-z][a-z\d+.-]*:/i.test(url)) {
    try {
      return SAFE_PROTOCOLS.has(new URL(url).protocol.toLowerCase()) ? url : "";
    } catch {
      return "";
    }
  }
  return url.startsWith("//") ? "" : url;
}
