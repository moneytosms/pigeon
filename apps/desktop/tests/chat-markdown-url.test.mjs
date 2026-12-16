import test from "node:test";
import assert from "node:assert/strict";
import { safeMarkdownUrl } from "../src/chat-markdown-url.mjs";

test("markdown URLs allow safe web, mail, and relative links", () => {
  for (const url of [
    "https://example.com",
    "http://example.com",
    "mailto:a@example.com",
    "/help",
    "#section",
  ]) {
    assert.equal(safeMarkdownUrl(url), url);
  }
});

test("markdown URLs reject executable and protocol-relative links", () => {
  for (const url of [
    "javascript:alert(1)",
    "data:text/html,hi",
    "file:///etc/passwd",
    "//example.com/path",
  ]) {
    assert.equal(safeMarkdownUrl(url), "");
  }
});
