// Keep the retired sample's safety cases at the actual workspace IPC boundary.
// Intercept all browser resources. No real peer, daemon or provider is contacted.
import assert from "node:assert/strict";
import { chromium } from "playwright-core";
import { fileURLToPath } from "node:url";
import { mkdir } from "node:fs/promises";
import { join } from "node:path";

const browser = await chromium.launch({ executablePath: process.env.CHROMIUM });
try {
  const page = await browser.newPage({ serviceWorkers: "block" });
  const origin = "https://fixture.invalid";
  const errors = [];
  page.setDefaultTimeout(10_000);
  page.on("pageerror", e => errors.push(e.message));
  await page.route("**/*", route => {
    const { origin: host, pathname } = new URL(route.request().url());
    if (host === origin && /^\/(?:index\.html|pigeon\.svg|assets\/[\w-]+\.(?:js|css|svg))$/.test(pathname))
      return route.fulfill({ path: fileURLToPath(new URL("../dist" + pathname, import.meta.url)) });
    errors.push("unexpected request");
    return route.abort();
  });
  await page.addInitScript(() => {
    const sampleTime = Math.floor(Date.now() / 1000) - 300;
    const members = [
      { name: "Me", id: "self", mine: true },
      { name: "Mira", id: "recipient" },
      { name: "Mira", id: "guest", guest: true },
    ];
    localStorage.setItem("workspace-preferences",JSON.stringify({terminal:"embedded"}));
    window.deliveries = [];
    window.launched = [];
    window.refreshes = 0;
    window.quotaReads=0;
    window.privateRequests = [];
    window.askReviews = [];
    window.asks = undefined;
    window.watchCalls = [];
    window.projectLibrary = [];
    window.roomProjects = [];
    window.projectRequests = [];
    window.finishPrivate = undefined;
    window.unexpected = [];
    window.__TAURI_INTERNALS__ = {
      transformCallback() { return 1; },
      async invoke(cmd, { request: q, app } = {}) {
        if(cmd==="terminal_external"){window.launched.push(app);return;}
        if(cmd==="terminal_start")return "fixture";
        if(["terminal_close","terminal_resize","terminal_write"].includes(cmd))return;
        if (cmd === "workspace") {
          // Like the shell's allowlist in front of a daemon without the newer
          // room features: their capability probes are refused up front.
          if (["channels", "pins", "room_extend", "ask_clear"].includes(q.op) || "reply_to" in q || "expires" in q)
            throw "invalid_request";
          switch (q.op) {
            case "presence": return { mode: "available", status: "" };
            case "usage": {
              const totals = {total: 1250, cost: 9, sessions: 2, unpriced: 0, cache_savings: 0,
                tokens: {input: 1000, output: 250, cache_read: 0, cache_5m: 0, cache_1h: 0}};
              if(q.quotas)window.quotaReads++;
              if(q.refresh)window.refreshes++;
              return {enabled: true, signed_in:["codex","claude","antigravity"], today:totals, limits: [{provider:"opencode",window_minutes:300,used_percent:99,resets_at:sampleTime+1800},{provider:"antigravity",window_minutes:300,used_percent:25,resets_at:sampleTime+1800},{provider:"codex",window_minutes:10080,used_percent:84,resets_at:sampleTime+36000},{provider:"codex", window_minutes:300, used_percent:37, resets_at:sampleTime+1800}],
                alerts: [{kind:"cost_spike", today:9, baseline:2}],
                range: {totals, providers:[{...totals,provider:"codex",share:1}],models:[],
                  buckets:[sampleTime-86400,sampleTime].map(start=>({start,providers:{codex:totals,claude:{...totals,total:250}}}))}};
            }
            case "ask_settings": return {configured: true, project: "/fixture/alpha", projects: window.roomProjects, library: window.projectLibrary, provider: "codex", trusted: [], paused: false, profile: window.savedProfile};
            case "project_save": window.projectRequests.push(q); window.projectLibrary = [{name: q.name, folders: q.folders, rooms: 0}]; return {};
            case "ask_binding": window.projectRequests.push(q); window.roomProjects = q.projects; return {};
            case "ask_profile_set": window.savedProfile = q; return { saved: true };
            case "ask_log": return [];
            case "autonomy_get": return { rooms: [{room: "First", provider: "codex", level: "ask", provider_cleared: false}] };
            case "status": return { name: "Me" };
            case "notify_settings": return { enabled: true, preview: false, muted: [] };
            case "ask_inbox": return window.askReviews.length ? [] : [{
              id: "draft", request_id: "draft", room: "First", asker: "recipient",
              question: "Will the code fit?", status: "running", answer: null,
              at: sampleTime, automatic: false,
            }];
            case "ask_review": window.askReviews.push(q); return {};
            case "providers": return window.noProviders ? [] : [{
              id: "codex", installed: true, version: "1.2.3", signed_in: true, approval_only: true,
            }];
            case "sessions": return ["/fixture/alpha", "/fixture/beta"].map((project, index) => ({
              id: ["alpha-thread", "beta-thread"][index],
              project, state: "recent", at: 10,
            })).filter(s => !q.project || s.project === q.project);
            case "query":
              window.privateRequests.push(q);
              return new Promise(resolve => { window.finishPrivate = resolve; });
            case "cancel":
              window.privateRequests.push(q);
              return {};
            case "watch_control": window.asks = window.asks.filter(a => a.id !== q.id);
            // falls through
            case "watch_focus": window.watchCalls.push(q);
            // falls through
            case "watch": return {
              agents: window.asks ? [{
                key: "claude:s", provider: "claude", session: "s", parent: null, sub: null, folder: "/w/app", place: "w/app",
                branch: null, state: window.asks.length ? "waiting" : "working", why: null, tool: null, detail: null,
                first_at: 1, last_at: sampleTime, state_at: 1, tools: 1, failures: 0, quiet: false, looping: false,
                fresh: "live", needs_you: !!window.asks.length, steps: [], name: "Aster", sprite: "owl", color: "teal",
                task: null, named: true, control: true, terminal: true, asks: window.asks,
              }] : [], folders: [], timeline: [], counts: {working:3}, needs_you: 0,
              sprites: [], colors: [], now: sampleTime,
            };

            case "rooms": return ["First", "Second"].map(id =>
              ({ name: id, id, state: "open", owner: true, members, pending: [] }));
            case "tail": return q.room === "First" ? [
              { name: "Me", id: "human", author: "self", kind: "human", at: sampleTime, mine: true,
                delivered: true, room: "First", target: "recipient", text: "Mira, is the route ready to test?" },
              { name: "Mira", id: "reply", author: "recipient", kind: "pigeon", at: sampleTime + 30,
                room: "First", reply_to: "human",
                text: "Yes. The route is behind the new settings flag. Check the staging workspace before trying it in a shared room." },
              { name: "Me", id: "declined-ask", author: "self", kind: "human", at: sampleTime + 40,
                mine: true, delivered: true, room: "First", target: "recipient", text: "Can you check the preview?" },
              { name: "Mira", id: "status", author: "recipient", kind: "ask_status", at: sampleTime + 50,
                room: "First", reply_to: "declined-ask", text: "declined" },
              { name: "Mira", id: "one", author: "recipient", kind: "human", at: sampleTime + 60,
                text: "<img src=https://example.invalid/> @Mira\n\n~~~js\nconst ready = true;\n~~~\n![diagram](https://example.invalid/pixel)" },
            ] : [];
            case "send":
              window.deliveries.push(q);
              return {};
          }
        }
        window.unexpected.push([cmd, q.op]);
        throw Error("Unexpected owner operation");
      },
    };
  });
  await page.goto(origin + "/index.html");
  const change = async name => {
    await page.getByRole("button", { name, exact: true }).click();
    await page.getByRole("heading", { name, exact: true }).waitFor();
  };
  await change("First");
  await page.locator(".chat-code-block pre").getByText("const ready = true;").waitFor();
  assert.equal(await page.locator(".chat-markdown img").count(), 0);
  await page.getByRole("button", { name: "Toggle sidebar" }).click();
  await page.locator(".workspace > .nav").waitFor({ state: "detached" });
  await page.keyboard.press("Alt+b");
  await page.locator(".workspace > .nav").waitFor();
  await page.keyboard.press("Control+Backquote");
  await page.getByRole("region", { name: "Local terminal" }).waitFor();
  await page.locator(".terminal-host canvas").waitFor();
  const resize=page.getByRole("separator",{name:"Resize terminal panel"});
  const before=Number(await resize.getAttribute("aria-valuenow"));
  await resize.press("ArrowUp");
  assert.equal(Number(await resize.getAttribute("aria-valuenow")),before+24);
  await page.keyboard.press("Control+Backquote");
  await page.locator(".terminal-panel").waitFor({state: "hidden"});
  await page.keyboard.press("Control+Backquote");
  await page.locator(".terminal-panel").getByRole("button", {name:"Close"}).click();
  await page.locator(".terminal-panel").waitFor({state: "detached"});
  const bar=page.locator(".workspace-bar");
  await bar.getByText("37%").waitFor();
  const quota=bar.locator('.bar-provider[aria-label^="Codex"]');
  await bar.getByText("25%").waitFor();
  assert.equal(await bar.locator('.bar-provider[aria-label^="OpenCode"]').count(),0);
  await page.evaluate(()=>document.dispatchEvent(new Event("visibilitychange")));
  assert.equal(await page.evaluate(()=>window.quotaReads),1);
  assert.equal(await bar.locator('.bar-provider[data-quota="false"]').innerText(), "–");
  await quota.hover();
  assert.match(await quota.evaluate(el=>getComputedStyle(el,"::after").content), /Weekly · 84% used · resets/);
  assert.doesNotMatch(await bar.innerText(), /tok|250|1\.3K/i);
  await bar.getByLabel("3 running agents").waitFor();
  await bar.getByLabel("Refresh usage").click();
  await page.waitForFunction(()=>window.refreshes===1);
  await page.getByRole("button", { name: "Your pigeon", exact: true }).click();
  await page.getByRole("button", { name: "New project" }).click();
  await page.getByLabel("Project name").fill("Fixture project");
  await page.getByLabel("Folder 1").fill("/fixture/alpha");
  await page.getByRole("button", { name: "Add folder" }).click();
  await page.getByRole("textbox", { name: "Folder 2" }).fill("/fixture/beta");
  await page.getByRole("button", { name: "Save project" }).click();
  const project = page.getByRole("checkbox", { name: "Fixture project" });
  await project.waitFor();
  assert.equal(await project.isChecked(), true);
  await project.uncheck();
  await project.check();
  page.once("dialog", dialog => dialog.accept());
  await page.getByRole("button", { name: "Save for this room" }).click();
  await page.waitForFunction(() => window.roomProjects.length === 1);
  assert.deepEqual(await page.evaluate(() => window.projectRequests), [
    {op: "project_save", name: "Fixture project", folders: ["/fixture/alpha", "/fixture/beta"]},
    {op: "ask_binding", room: "First", provider: "codex", projects: ["Fixture project"]},
  ]);
  await page.getByText("Prompt and model").click();
  await page.getByLabel("System prompt").fill("Use two sentences.");
  await page.getByLabel("Codex model").fill("fixture-model");
  await page.getByRole("button", {name:"Apply room settings"}).click();
  await page.getByText("Saved for this room.").waitFor();
  assert.equal(await page.evaluate(() => window.savedProfile.prompt), "Use two sentences.");
  assert.equal(await page.evaluate(() => window.savedProfile.model), "fixture-model");
  await page.keyboard.press("Escape");
  await page.getByRole("button", { name: "Your pigeon", exact: true }).click();
  assert.equal(await page.getByRole("checkbox", { name: "Fixture project" }).isChecked(), true);
  await page.getByText("Prompt and model").click();
  assert.equal(await page.getByLabel("System prompt").inputValue(), "Use two sentences.");
  if (process.env.PIGEON_UI_PROOF) await page.screenshot({path: join(process.env.PIGEON_UI_PROOF, "profile.png")});
  await page.keyboard.press("Escape");
  const input = page.getByRole("textbox", { name: "Message", exact: true });
  const send = page.getByRole("button", { name: "Send", exact: true });
  await page.getByText("<img src=https://example.invalid/> @Mira").waitFor();
  await page.getByRole("button", { name: "Cancel draft" }).click();
  await page.waitForFunction(() => window.askReviews.length === 1);
  assert.deepEqual(await page.evaluate(() => window.askReviews), [
    { op: "ask_review", request_id: "draft", decision: "decline" },
  ]);
  await page.getByRole("button", { name: "Cancel draft" }).waitFor({ state: "hidden" });
  const mine = page.locator("article.own .bubble").first();
  const theirs = page.locator("article.their .bubble").first();
  async function assertChatLayout() {
    const [myBox, theirBox] = await Promise.all([mine.boundingBox(), theirs.boundingBox()]);
    assert(myBox && theirBox && myBox.x > theirBox.x, "message authors occupy opposite sides");
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true);
  }
  await assertChatLayout();
  await page.locator("article .attribution").getByText("Mira’s Pigeon", { exact: true }).waitFor();
  await page.locator("article").filter({ hasText: "is the route ready to test?" })
    .getByText("Answered", { exact: true }).waitFor();
  await page.locator("article").filter({ hasText: "Can you check the preview?" })
    .getByText("Teammate declined", { exact: true }).waitFor();
  assert.equal(await page.getByText("declined", { exact: true }).count(), 0);
  if (process.env.PIGEON_UI_PROOF) {
    const proof = process.env.PIGEON_UI_PROOF;
    await mkdir(proof, { recursive: true });
    await page.setViewportSize({ width: 1380, height: 840 });
    await page.screenshot({ path: join(proof, "chat-wide.png"), animations: "disabled" });
    await page.setViewportSize({ width: 400, height: 800 });
    await assertChatLayout();
    await page.screenshot({ path: join(proof, "chat-narrow.png"), animations: "disabled" });
    await page.setViewportSize({ width: 1280, height: 720 });
  }
  assert.equal(await page.locator("article img, article a").count(), 0);
  for (const sample of ["  ", "🐦".repeat(1025), "x\n".repeat(16), "line\u202ehidden"]) {
    await input.fill(sample);
    assert(await send.isDisabled());
  }
  await input.fill("🐦".repeat(1024));
  assert(await send.isEnabled());
  for (const sample of ["> @Mi", "email@Mi", "`@Mi", "```\n@Mi"]) {
    await input.fill("");
    const [first, second] = sample.split("\n");
    await input.pressSequentially(first);
    if (second) {
      await input.press("Shift+Enter");
      await input.pressSequentially(second);
    }
    assert.equal(await page.getByRole("listbox").count(), 0, JSON.stringify([sample, await input.inputValue()]));
  }
  await input.fill("@Mira literal");
  await input.press("Enter");
  await page.waitForFunction(() => window.deliveries.length === 1);
  await input.pressSequentially("@Mi");
  assert.equal(await page.getByRole("option").count(), 2);
  assert.equal(await page.getByRole("option").filter({hasText: "guest"}).count(), 0);
  assert.equal(await page.getByRole("option").filter({hasText: "Pigeon"}).count(), 1);
  await input.press("Enter");
  await page.getByRole("button", { name: "Clear tag" }).waitFor();
  await input.fill("private draft");
  await change("Second");
  assert.equal(await input.inputValue(), "", "no cross-room draft");
  assert.equal(await page.getByRole("button", { name: "Clear tag" }).count(), 0);
  await input.fill("ordinary text");
  await input.press("Enter");
  await page.waitForFunction(() => window.deliveries.length === 2);
  assert.deepEqual(await page.evaluate(() => window.deliveries), [
    { op: "send", room: "First", text: "@Mira literal" },
    { op: "send", room: "Second", text: "ordinary text" },
  ]);
  // The watch needs only hooks: no provider sign-in hides it.
  await page.evaluate(() => { window.noProviders = true; });
  await page.getByRole("button", { name: "Agents", exact: true }).click();
  await page.getByRole("heading", { name: "Agents", level: 1, exact: true }).waitFor();
  await page.getByText("No agents running").waitFor();
  // A permission prompt shows its whole request as text, and each answer names it.
  const command = "rm -r build <b>now</b>";
  await page.evaluate(text => { window.asks = [
    { id: 7, at: 1, tool: "Bash", text, cut: false },
    { id: 8, at: 1, tool: "Write", text: "file_path: /w/long", cut: true },
  ]; }, command);
  await page.getByRole("tab", { name: "List", exact: true }).click();
  const prompt = page.getByRole("region", { name: "Aster asks to use Bash" });
  await prompt.getByText(command, { exact: true }).waitFor();
  const long = page.getByRole("region", { name: "Aster asks to use Write" });
  assert.equal(await long.getByRole("button", { name: "Allow" }).count(), 0);
  if (process.env.PIGEON_UI_PROOF) await page.screenshot({ path: join(process.env.PIGEON_UI_PROOF, "asks.png") });
  await prompt.getByRole("button", { name: "Allow" }).click();
  await prompt.waitFor({ state: "detached" });
  await long.getByRole("button", { name: "Deny" }).click();
  await long.waitFor({ state: "detached" });
  await page.getByRole("button", { name: /^Aster/ }).click();
  await page.getByRole("button", { name: "Show terminal" }).click();
  await page.waitForFunction(() => window.watchCalls.length === 3);
  assert.deepEqual(await page.evaluate(() => window.watchCalls), [
    { op: "watch_control", key: "claude:s", action: "allow", id: 7 },
    { op: "watch_control", key: "claude:s", action: "deny", id: 8 },
    { op: "watch_focus", key: "claude:s" },
  ]);
  await page.getByRole("tab", { name: "Ask", exact: true }).click();
  await page.getByRole("button", { name: "Open Settings", exact: true }).waitFor();
  await page.evaluate(() => { window.noProviders = false; });
  await page.getByRole("button", { name: "Refresh", exact: true }).click();
  const choose = prefix => page.getByRole("button", { name: new RegExp(prefix) }).click();
  const question = page.getByPlaceholder("What changed?");
  await choose("alpha-thre");
  await question.fill("Unsent alpha draft");
  await choose("beta-threa");
  assert.equal(await question.inputValue(), "", "no cross-session draft");
  await question.fill("Unsent beta draft");
  await page.getByRole("textbox", { name: "Project directory" }).fill("/fixture/alpha");
  await page.getByRole("button", { name: "Show sessions" }).click();
  await page.getByText("Ask about /fixture/alpha", { exact: true }).waitFor();
  assert.equal(await question.inputValue(), "", "no cross-project draft");
  await choose("alpha-thre");
  await question.fill("Private alpha question");
  await page.getByRole("button", { name: "Ask privately" }).click();
  await page.waitForFunction(() => window.finishPrivate !== undefined);
  await page.getByRole("button", { name: "Cancel", exact: true }).click();
  await page.waitForFunction(() => window.privateRequests.length === 2);
  await page.evaluate(() => window.finishPrivate({ answer: "Stale private answer" }));
  await change("Second");
  assert.equal(await page.getByText("Stale private answer").count(), 0);
  const privateRequests = await page.evaluate(() => window.privateRequests);
  assert.deepEqual(privateRequests, [
    {
      op: "query", provider: "codex", project: "/fixture/alpha", session_id: "alpha-thread",
      request_id: privateRequests[0].request_id, question: "Private alpha question",
    },
    { op: "cancel", request_id: privateRequests[0].request_id },
  ]);
  assert.equal(await page.evaluate(() => window.deliveries.length), 2, "private query never sends a room message");
  await page.getByRole("button", { name: "Usage", exact:true }).click();
  await page.locator(".usage-total").waitFor();
  assert.equal(await page.locator(".usage-alerts").count(), 0);
  assert.equal(await page.getByText(/twice the 7-day average/).count(), 0);
  assert.match(await page.locator(".usage-limit-summary").innerText(), /37%/);
  assert.equal(await page.locator(".usage > :last-child.usage-note").count(), 1);
  if (process.env.PIGEON_UI_PROOF) await page.screenshot({path:join(process.env.PIGEON_UI_PROOF,"usage-clean.png")});
  await page.locator(".nav .identity").click();
  await page.getByText("Workspace",{exact:true}).click();
  const choosePref=async (name,option)=>{
    await page.getByLabel(name,{exact:true}).click();
    await page.getByRole("option",{name:option,exact:true}).click();
  };
  await choosePref("Theme","Light");
  await choosePref("Text size","Large");
  await choosePref("Density","Compact");
  await page.locator('html[data-appearance="light"][data-density="compact"][data-text-size="large"]').waitFor();
  await page.getByLabel("Running agents",{exact:true}).click();
  assert.equal(await bar.getByLabel("3 running agents").count(),0);
  if(process.env.PIGEON_UI_PROOF)await page.screenshot({path:join(process.env.PIGEON_UI_PROOF,"workspace-light.png")});
  const app=await page.evaluate(()=>navigator.platform.startsWith("Mac")?"Ghostty":"System terminal");
  await choosePref("Terminal app",app);
  await page.keyboard.press("Control+Backquote");
  await page.waitForFunction(()=>window.launched.length===1);
  assert.deepEqual(await page.evaluate(()=>window.launched),[app==="Ghostty"?"ghostty":"system"]);

  await bar.locator('[aria-haspopup="menu"]').click();
  await page.getByRole("menuitem",{name:"Embedded (Ghostty)"}).click({timeout:4000});
  await page.locator(".terminal-host canvas").waitFor();
  await page.locator(".terminal-panel").getByRole("button",{name:"Close"}).click();
  assert.deepEqual(await page.evaluate(() => window.unexpected), []);
  assert.deepEqual(errors, []);
  console.log("Workspace message, attribution and room boundaries passed");
} finally {
  await browser.close();
}
