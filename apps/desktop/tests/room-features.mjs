// Channels, topics, pins, replies, room lifetime, invite expiry, per-room
// pause and the join wait screen, against a fixture daemon that offers every
// newer operation. Intercepts all browser resources; contacts nothing real.
import assert from "node:assert/strict";
import { chromium } from "playwright-core";
import { fileURLToPath } from "node:url";

const ROOM = "a".repeat(32);
const PENDING = "c".repeat(32);
const HOST = "0123456789abcdef".repeat(4);
const link =
  "https://moneytosms.github.io/pigeon/guest/#" +
  Buffer.from(JSON.stringify({ room: PENDING, host: HOST, nonce: "d".repeat(64), relay: 0 })).toString("base64url");

const browser = await chromium.launch({ executablePath: process.env.CHROMIUM });
try {
  const page = await browser.newPage({ serviceWorkers: "block", viewport: { width: 1280, height: 800 } });
  const origin = "https://fixture.invalid";
  const errors = [];
  page.setDefaultTimeout(10_000);
  page.on("pageerror", (e) => errors.push(e.message));
  page.on("dialog", (d) => d.accept());
  await page.route("**/*", (route) => {
    const { origin: host, pathname } = new URL(route.request().url());
    if (host === origin && /^\/(?:index\.html|pigeon\.svg|assets\/[\w-]+\.(?:js|css))$/.test(pathname))
      return route.fulfill({ path: fileURLToPath(new URL("../dist" + pathname, import.meta.url)) });
    errors.push("unexpected request");
    return route.abort();
  });
  await page.addInitScript(({ ROOM, PENDING }) => {
    const NO_ROOM = "0".repeat(32);
    const ME = "9".repeat(64);
    const now = Math.floor(Date.now() / 1000);
    const id = (c) => c.repeat(32);
    const members = [
      { name: "Me", id: ME, mine: true },
      { name: "Mira", id: "f0".repeat(32) },
    ];
    const question = {
      id: id("1"), room: ROOM, channel: ROOM, author: "f0".repeat(32), name: "Mira",
      text: "Is the build green?", at: now - 120, kind: "human", mine: false, delivered: true,
    };
    const general = [
      question,
      { id: id("2"), room: ROOM, channel: ROOM, author: ME, name: "Me", text: "Yes, all green",
        at: now - 60, kind: "human", mine: true, delivered: true, reply_to: id("1") },
    ];
    const frontend = [
      { id: id("3"), room: ROOM, channel: id("d"), author: ME, name: "Me", text: "Frontend only",
        at: now - 30, kind: "human", mine: true, delivered: true },
    ];
    const channel = (cid, name, extra) => ({
      id: cid, name, category: null, archived: false, general: false, topic: null, context: {}, pins: [], ...extra,
    });
    const list = {
      room: ROOM, owner: true, version: 4,
      channels: [
        channel(ROOM, "general", {
          general: true, topic: "Daily standup notes",
          context: { purpose: "Ship the beta", owners: "Ada" }, pins: [id("1")],
        }),
        channel(id("d"), "frontend", { category: "Build" }),
        channel(id("e"), "backend", { category: "Build" }),
        channel(id("b"), "launch", { archived: true }),
      ].map((c, i) => ({ ...c, position: i + 1 })),
    };
    window.calls = [];
    window.unexpected = [];
    let joined = false;
    let roomPaused = false;
    const record = (q, value) => {
      window.calls.push(q);
      return value;
    };
    window.__TAURI_INTERNALS__ = {
      async invoke(cmd, { request: q }) {
        if (cmd !== "workspace") throw "invalid_request";
        // Probes name a room that cannot exist; answer like the newer daemon.
        if (q.room === NO_ROOM || q.room === "probe") {
          if (q.op === "pins") return { room: q.room, channel: q.room, pins: [] };
          throw q.op === "ask_clear" ? "invalid_room" : q.op === "send" ? "send_refused" : "room_unavailable";
        }
        switch (q.op) {
          case "status": return { name: "Me" };
          case "ask_inbox": return [];
          case "usage": return {enabled:false};
          case "presence": return {mode:"available",status:""};
          case "rooms": return [
            { id: ROOM, name: "Launch room", owner: true, state: "open", ends: now + 86400, mine: ME, members, pending: [] },
            ...(joined ? [{ id: PENDING, name: "Joining…", owner: false, state: "pending", ends: null, mine: ME, members: [], pending: [] }] : []),
          ];
          case "tail":
            if (q.room !== ROOM) return [];
            return q.channel === id("d") ? frontend : q.channel === id("b") ? [] : general;
          case "channels": return list;
          case "notify_settings": return { enabled: true, preview: false, muted: [] };
          case "watch": return {
            agents: [], folders: [], timeline: [], counts: {}, needs_you: 0, sprites: [], colors: [], now,
          };
          case "pins": return { room: ROOM, channel: ROOM, pins: [{ id: id("1"), message: question }] };
          case "ask_settings":
            return { configured: false, provider: "", project: "", paused: false, room_paused: roomPaused, trusted: [] };
          case "ask_pause": roomPaused = q.paused; return record(q, { room: q.room, paused: q.paused });
          case "invite":
            return record(q, { id: ROOM, room: ROOM, link: "https://moneytosms.github.io/pigeon/guest/#fixture",
              expires_at: now + (q.expires ?? 86400) });
          case "join": joined = true; return record(q, { id: PENDING, room: PENDING, state: "pending" });
          case "send": case "pin": case "unpin": case "channel_create": case "channel_move":
          case "channel_archive": case "channel_rename": case "channel_topic": case "room_extend":
          case "room_end": case "room_rename": case "room_leave": case "ask_clear":
            return record(q, {});
        }
        window.unexpected.push(q.op);
        throw "unsupported";
      },
    };
  }, { ROOM, PENDING });
  await page.goto(origin + "/index.html");
  const button = (name) => page.getByRole("button", { name, exact: true });
  const called = async (expected) => {
    await page.waitForFunction(
      (e) => window.calls.some((c) => JSON.stringify(Object.entries(c).sort()) === JSON.stringify(Object.entries(e).sort())),
      expected,
    ).catch(async () => assert.fail("missing " + JSON.stringify(expected) + " in " + JSON.stringify(await page.evaluate(() => window.calls))));
  };
  const close = async () => {
    await page.getByRole("dialog").getByRole("button", { name: "Close", exact: true }).click();
    await page.getByRole("dialog").waitFor({ state: "hidden" });
  };

  await button("Launch room").click();
  await page.getByRole("heading", { name: "Launch room", exact: true }).waitFor();
  await page.getByText(/^Room ends in 2[34] hours$/).waitFor();

  // Channels in the sidebar, grouped, with the archived one read-only.
  const channels = page.getByRole("navigation", { name: "Channels" });
  await channels.getByRole("button", { name: "#frontend", exact: true }).waitFor();
  await channels.getByRole("group", { name: "Build" }).getByRole("button", { name: "#backend", exact: true }).waitFor();
  await channels.getByRole("group", { name: "Archived" }).getByRole("button", { name: "#launch, archived" }).waitFor();

  const rooms = page.getByRole("navigation", {name:"Your rooms"});
  assert.equal(await rooms.getByRole("button",{name:"Local",exact:true}).count(),0);
  const branch = rooms.locator(".room-branch").filter({has:button("Launch room")});
  assert.equal(await branch.getByRole("navigation",{name:"Channels"}).count(),1);
  if(process.env.PIGEON_UI_PROOF)await page.screenshot({path:process.env.PIGEON_UI_PROOF+"/rooms-nested.png"});
  await button("Launch room").click();
  await channels.waitFor({state:"detached"});
  await button("Launch room").click();
  await channels.waitFor();
  // Topic and context under the channel name, as text.
  await page.getByText("Daily standup notes", { exact: true }).waitFor();
  await page.getByText("Ship the beta", { exact: true }).waitFor();
  assert.equal(await page.locator(".channel-bar a, .channel-bar img").count(), 0);

  // A reply shows what it answers; the pinned message is marked.
  const mine = page.locator("article.own").filter({ hasText: "Yes, all green" });
  await mine.locator(".quote").filter({ hasText: "Is the build green?" }).waitFor();
  await page.locator("article.their").filter({ hasText: "Is the build green?" }).getByText("Pinned").waitFor();

  // Reply: quote chip on the composer, then send with reply_to and channel.
  await page.locator("article.their").filter({hasText:"Is the build green?"}).hover();
  await button("Reply to Mira’s message").click();
  await page.getByText("Replying to").waitFor();
  const input = page.getByRole("textbox", { name: "Message", exact: true });
  await page.waitForFunction(() => document.activeElement?.getAttribute("aria-label") === "Message");
  await input.fill("Thanks");
  await input.press("Enter");
  await called({ op: "send", room: ROOM, text: "Thanks", channel: ROOM, reply_to: "1".repeat(32) });
  await button("Cancel reply").waitFor({ state: "detached" });

  // Pin and unpin as the owner.
  await mine.hover();
  await button("Pin your message").click();
  await called({ op: "pin", room: ROOM, channel: ROOM, message: "2".repeat(32) });
  await button("Pinned messages, 1").click();
  const sheet = page.getByRole("dialog");
  await sheet.getByText("Is the build green?").waitFor();
  await sheet.getByRole("button", { name: "Unpin this message" }).click();
  await called({ op: "unpin", room: ROOM, channel: ROOM, message: "1".repeat(32) });
  await close();

  // Switching channel filters the timeline; posting goes to that channel.
  await channels.getByRole("button", { name: "#frontend", exact: true }).click();
  await page.getByText("Frontend only").waitFor();
  assert.equal(await page.getByText("Yes, all green").count(), 0);
  await input.fill("Hello frontend");
  await input.press("Enter");
  await called({ op: "send", room: ROOM, text: "Hello frontend", channel: "d".repeat(32) });
  await channels.getByRole("button", { name: "#launch, archived" }).click();
  await page.getByText("#launch is archived. You can read it, but no one can post.").waitFor();
  assert.equal(await input.count(), 0);

  // Owner channel management: add, reorder, archive.
  await button("Add a channel").click();
  await sheet.getByRole("textbox", { name: "New channel" }).fill("#design");
  await sheet.getByRole("combobox", { name: "Category (optional)" }).fill("Build");
  await sheet.getByRole("button", { name: "Add channel" }).click();
  await called({ op: "channel_create", room: ROOM, name: "design", category: "Build" });
  assert(await sheet.getByRole("button", { name: "Move #frontend up" }).isDisabled());
  await sheet.getByRole("button", { name: "Move #backend up" }).click();
  await called({ op: "channel_move", room: ROOM, channel: "e".repeat(32), position: 2 });
  await sheet.getByRole("button", { name: "Archive #frontend" }).click();
  await called({ op: "channel_archive", room: ROOM, channel: "d".repeat(32), archived: true });
  assert.equal(await sheet.getByRole("button", { name: "Archive #general" }).count(), 0);
  await close();

  // Room settings: end time, this room's pigeon, end now.
  await button("Room settings").click();
  await sheet.getByRole("button", { name: "Extend by 24 hours" }).click();
  await called({ op: "room_extend", room: ROOM, ends: "24h" });
  await sheet.getByRole("button", { name: "Pause here" }).click();
  await called({ op: "ask_pause", room: ROOM, paused: true });
  await sheet.getByRole("button", { name: "Resume here" }).waitFor();
  await sheet.getByRole("button", { name: "End room now" }).click();
  await called({ op: "room_end", room: ROOM });
  await sheet.waitFor({ state: "hidden" });

  // Invite: expiry shown, lifetime choice, host fingerprint.
  await button("Invite").click();
  await called({ op: "invite", room: ROOM });
  await sheet.getByText("Works once, until").waitFor();
  await sheet.getByText("9999 9999 9999 9999").waitFor();
  await sheet.getByLabel("Link lasts").click();
  await sheet.getByRole("option",{name:"1 hour",exact:true}).click();
  await called({ op: "invite", room: ROOM, expires: 3600 });
  await close();

  // Join: room name and host fingerprint on the same waiting screen.
  await button("Join a room").click();
  const invite = sheet.getByRole("textbox", { name: "Invite link" });
  // A bad link says what to do next instead of doing nothing.
  await invite.fill("hello not a link");
  await sheet.getByRole("button", { name: "Ask to join" }).click();
  await sheet.getByText("That isn’t an invite link. Paste the whole link you were sent.").waitFor();
  const [guest, body] = link.split("#");
  const stale = { ...JSON.parse(Buffer.from(body, "base64url")), expires: 1 };
  await invite.fill(guest + "#" + Buffer.from(JSON.stringify(stale)).toString("base64url"));
  await sheet.getByRole("button", { name: "Ask to join" }).click();
  await sheet.getByText("This invite has expired. Ask the host for a new link.").waitFor();
  await invite.fill(link);
  await sheet.getByRole("button", { name: "Ask to join" }).click();
  await called({ op: "join", link });
  const waiting = page.locator(".joining");
  await waiting.getByText("0123 4567 89AB CDEF").waitFor();
  await waiting.getByText("Shown once the host approves you").waitFor();
  await waiting.getByRole("button", { name: "Cancel request" }).click();
  await called({ op: "room_leave", room: PENDING });

  // Narrow window: no sideways scroll; channels live in the rooms sheet.
  await page.setViewportSize({ width: 400, height: 800 });
  await button("Show rooms").click();
  await sheet.getByRole("button", { name: "Launch room", exact: true }).click();
  await sheet.waitFor({ state: "hidden" });
  await page.getByText("Daily standup notes", { exact: true }).waitFor();
  assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true);
  await button("Show rooms").click();
  await sheet.getByRole("button", { name: "#backend", exact: true }).click();
  await sheet.waitFor({ state: "hidden" });
  await page.locator(".channel-bar").getByText("backend", { exact: true }).waitFor();
  assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true);

  assert.deepEqual(await page.evaluate(() => window.unexpected), []);
  assert.deepEqual(errors, []);
  console.log("Room channels, replies, pins, lifetime, invite expiry, pause and join details passed");
} finally {
  await browser.close();
}
