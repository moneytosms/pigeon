// Exercise the production entry with both transports substituted at build time.
// The simulated pages are served from memory, never a listening service.
import { build } from "vite";
import { chromium } from "playwright-core";
import { strict as assert } from "node:assert";
import { readFile } from "node:fs/promises";
import config from "../vite.live.config.mjs";

const tabCode = Array(3).fill("a".repeat(43)).join(".");
const hostedCode = "pigeon1." + Array(4).fill("a".repeat(43)).join(".");
const testTransport = `
  async function start(invite,role,code,emit) {
    const s={phase:role==="host"?"waiting":"verify",pin:"a".repeat(64),code:role==="host"?invite:"",messages:[],sending:false,count:1,expires:Math.floor(Date.now()/1000)+1800};
    window.requestGuest=()=>{ s.phase="verify";emit(s); };
    emit(s);
    return {
       verify(pin){if(pin!=="b".repeat(64))throw Error();s.phase="open";s.count=2;emit(s)},
       send(body){s.messages.push({mine:true,body,delivered:true});emit(s)},
       close(){},end(){},deny(){s.phase="waiting";emit(s)}
    };
  }
  export const startRtc=start.bind(null,"${tabCode}"), startHosted=start.bind(null,"${hostedCode}");
`;
const { output } = await build({
  ...config,
  configFile: false,
  logLevel: "error",
  build: { write: false },
  plugins: [
    {
      name: "isolated-ui-test",
      enforce: "pre",
      resolveId(id) {
        if (id === "./rtc.ts" || id === "./hosted.ts") return "\0fixture";
      },
      load(id) {
        if (id === "\0fixture") return testTransport;
      },
    },
  ],
});
const files = new Map(
  output.map((f) => ["/" + f.fileName, f.type === "asset" ? f.source : f.code]),
);
files.set(
  "/pigeon.svg",
  await readFile(new URL("../public/pigeon.svg", import.meta.url)),
);
const origin = "http://127.0.0.1:49157";
const browser = await chromium.launch({ executablePath: process.env.CHROMIUM });
try {
  const page = await browser.newPage({
    serviceWorkers: "block",
    viewport: { width: 680, height: 480 },
  });
  page.setDefaultTimeout(4000);
  const errors = [];
  page.on("pageerror", (err) => errors.push(err.message));
  await page.route("**/*", async (route) => {
    const url = new URL(route.request().url());
    const name = url.pathname === "/" ? "/index.html" : url.pathname;
    if (url.origin !== origin || !files.has(name)) {
      errors.push("unexpected request");
      return route.abort();
    }
    return route.fulfill({
      body: files.get(name),
      contentType: name.endsWith(".js")
        ? "text/javascript"
        : name.endsWith(".css")
          ? "text/css"
          : name.endsWith(".svg")
            ? "image/svg+xml"
            : "text/html",
    });
  });
  const button = (name) => page.getByRole("button", { name, exact: true });
  const field = (name) => page.getByLabel(name, { exact: true });
  await page.addInitScript(() =>
    Object.defineProperty(navigator, "clipboard", {
      value: {
        writeText: async (value) => {
          window.fixtureLink = value;
        },
      },
    }),
  );
  await page.goto(origin + "/?unexpected=1");
  await page.getByText(/without any invite/).waitFor();
  assert.equal(page.url(), origin + "/");
  for (const suffix of [
    "#join=bad",
    "#join=" + "a".repeat(2048),
    "?bad=1#join=" + tabCode,
  ]) {
    await page.goto("about:blank");
    await page.goto(origin + "/" + suffix);
    await page.getByText(/without any invite/).waitFor();
    assert.equal(page.url(), origin + "/");
    assert.equal(await field("Invite code").count(), 0);
  }
  for (const mode of ["Tab room", "Server room"]) {
    const code = mode === "Tab room" ? tabCode : hostedCode;
    await page.goto("about:blank");
    await page.goto(origin + "/#join=" + code);
    await button("Request to join").waitFor();
    assert.equal(page.url(), origin + "/");
    assert.equal(await field("Invite code").inputValue(), code);
    assert.equal(await field("Host pin").count(), 0);
    await page.reload();
    await button(mode).click();
    await button("Create a room").click();
    await button("Reveal invite").click();
    assert.equal(await field("Invite code").inputValue(), code);
    await button("Copy invite link").click();
    assert.equal(
      await page.evaluate(() => window.fixtureLink),
      origin + "/#join=" + code,
    );
    await page.evaluate(() => window.requestGuest());
    await field("Guest pin").waitFor();
    assert.equal(await field("Invite code").count(), 0);
    assert(await button("Approve guest").isDisabled());
    await field("Guest pin").fill("b".repeat(64));
    await button("Approve guest").click();
    const input = field("Message #general");
    await input.pressSequentially(":wave:");
    await input.press("Shift+Enter");
    await input.pressSequentially("<img src=x>");
    await input.press("Enter");
    assert.equal(
      await page.locator("article > div").textContent(),
      "👋\n<img src=x>",
    );
    assert.equal(await page.locator("img").count(), 0);
    await button("Leave").click();
    await button("Leave room").click();
    await button(mode).click();
    await button("Join a room").click();
    await field("Invite code").fill("https://invalid.test/code");
    assert(await button("Request to join").isDisabled());
    await field("Invite code").fill(code);
    await button("Request to join").click();
    await field("Host pin").fill("b".repeat(64));
    await button("Verify host").click();
    await input.waitFor();
    assert.equal(
      await page.evaluate(() => localStorage.length + sessionStorage.length),
      0,
    );
  }
  assert.deepEqual(errors, []);
  console.log("Live browser UI passed with synthetic transports");
} finally {
  await browser.close();
}
