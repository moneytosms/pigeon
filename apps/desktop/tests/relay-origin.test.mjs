import assert from "node:assert/strict";
import test from "node:test";
import { validRelayOrigin } from "../src/relay-origin.ts";

test("relay selection accepts one explicit HTTPS origin or a separate IPv4 loopback fixture", () => {
  assert.equal(validRelayOrigin("https://relay.example", "https://app.example"), true);
  assert.equal(validRelayOrigin("https://relay.example:8443", "https://app.example"), true);
  assert.equal(validRelayOrigin("http://127.0.0.1:4318", "http://127.0.0.1:4317"), true);
  assert.equal(validRelayOrigin("https://app.example", "https://app.example"), false);
  assert.equal(validRelayOrigin("http://127.0.0.1:4317", "http://127.0.0.1:4317"), false);
  assert.equal(validRelayOrigin("http://127.0.0.1:4318", "https://app.example"), false);
  assert.equal(validRelayOrigin("https://relay.example", "http://127.0.0.1:4317"), false);
});

test("disabled and noncanonical destinations are rejected without network contact", () => {
  const invalid = [
    "", null, undefined, 4318, "https://relay.example/",
    "https://relay.example/api", "https://relay.example#room",
    "https://relay.example?room=1", "http://relay.example",
    "https://relay.example:443", "https://relay.example:0",
    "http://127.0.0.1:0", "http://localhost:4318",
    "https://Relay.example", "https://relay.example.",
  ];
  for (const input of invalid) assert.equal(validRelayOrigin(input), false, String(input));
});


test("only an explicit IPv4 loopback companion can use a pinned HTTPS relay", () => {
  assert.equal(validRelayOrigin("https://relay.example", "http://127.0.0.1:4317", true), true);
  assert.equal(validRelayOrigin("https://relay.example", "http://localhost:4317", true), false);
  assert.equal(validRelayOrigin("https://relay.example", "http://127.0.0.2:4317", true), false);
  assert.equal(validRelayOrigin("https://relay.example", "https://public-site.example", true), false);
  assert.equal(validRelayOrigin("https://relay.example", "http://127.0.0.1:4317"), false);
});
