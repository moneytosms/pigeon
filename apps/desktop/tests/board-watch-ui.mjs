import assert from "node:assert/strict";
import { join } from "node:path";
import { chromium } from "playwright-core";
const browser = await chromium.launch({
  executablePath:
    process.env.CHROMIUM ||
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
  headless: true,
});
try {
  const page = await browser.newPage({
    viewport: { width: 1280, height: 900 },
  });
  const errors = [];
  page.on("pageerror", (error) => errors.push(error.message));
  await page.goto("http://127.0.0.1:4179/tests/board-watch-fixture.html");
  await page.getByText("Fix stalled sync").waitFor();
  const proof = process.env.PIGEON_UI_PROOF;
  if (proof) await page.screenshot({ path: join(proof, "board-1280.png") });
  await page.getByLabel("Find work").fill("guide");
  assert.equal(await page.getByText("Fix stalled sync").count(), 0);
  assert.equal(await page.getByText("Write guide").count(), 1);
  await page.getByLabel("Find work").fill("");
  await page.getByRole("tab", { name: "Agent", exact: true }).click();
  await page.getByText("Next up").waitFor();
  if (proof) await page.screenshot({ path: join(proof, "agent-board.png") });
  await page.getByLabel("Hide completed work").check();
  assert.equal(await page.getByText("Completed task").count(), 0);
  await page.getByLabel("Hide completed work").uncheck();
  await page.getByText("Completed task").waitFor();
  await page.getByText("Board design and schedule").click();
  await page.getByRole("button", { name: "Run now" }).waitFor();
  await page.getByRole("button", { name: "List fixture" }).click();
  await page.getByText("Aster", { exact: true }).waitFor();
  await page.getByLabel("Find an agent").fill("missing");
  await page.getByText("No agents match your search.").waitFor();
  await page.getByLabel("Find an agent").fill("");
  await page.getByLabel(/Show finished/).check();
  await page.getByText("Birch", { exact: true }).waitFor();
  await page.getByRole("button", { name: /Aster/ }).click();
  await page.getByText("Waiting for approval").first().waitFor();
  await page.getByRole("button", { name: "Live fixture" }).click();
  await page.keyboard.press("Escape");
  const node = page.getByRole("button", { name: /Aster, Needs you/ });
  await node.focus();
  await page.keyboard.press("Space");
  await page.getByRole("button", { name: "Close details" }).waitFor();
  await page.keyboard.press("Escape");
  assert.equal(
    await page.getByRole("button", { name: "Close details" }).count(),
    0,
  );
  for (const width of [1280, 680, 375]) {
    await page.setViewportSize({ width, height: 900 });
    if (proof)
      await page.screenshot({ path: join(proof, `watch-${width}.png`) });
    assert.equal(
      await page
        .locator(".watch")
        .evaluate((el) => el.getBoundingClientRect().right <= innerWidth),
      true,
      `overflow at ${width}`,
    );
  }
  await page.getByRole("button", { name: "Timeline fixture" }).click();
  await page.getByText("No recent activity.").waitFor();
  assert.deepEqual(errors, []);
  console.log("Board and watch UI passed");
} finally {
  await browser.close();
}
