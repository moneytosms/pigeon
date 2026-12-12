// Local-only review. No worker discovery, provider calls, room sends or log files.
import { observation, readRecord } from "./consult-record.mjs";
import { createRule } from "./consult-rule.mjs";
import { SnapshotInbox } from "../apps/desktop/src/consult.ts";

async function main(args) {
  const say = message => process.stdout.write(message + "\n");
  if (args.length === 1 && args[0] === "--live") {
    say("Unavailable: live provider isolation is not verified. Nothing was sent.");
    return 2;
  }
  let inbox, record, scope, rule;
  const interactive = process.stdin.isTTY && process.stdout.isTTY;
  const blocked = "Recorded review unavailable. Check the private summary and its age. Nothing was sent.";
  const current = () => {
    try { return readRecord().fingerprint === record.fingerprint; }
    catch { return false; }
  };
  if (args.length === 0) inbox = new SnapshotInbox();
  else if (args.length === 1 && args[0] === "--recorded") {
    if (!interactive) {
      say("Local review requires an interactive terminal. Nothing was sent.");
      return 2;
    }
    try {
      rule = createRule();
      record = readRecord();
      const sample = observation(record);
      scope = sample.scope;
      inbox = new SnapshotInbox(sample);
    } catch {
      say(blocked);
      return 2;
    }
  } else if (args.length === 4 && args[0] === "--counts" &&
    args.slice(1).every(v => /^(0|[1-9]\d{0,4})$/.test(v))) {
    const [passed, failed, pending] = args.slice(1).map(Number);
    if (passed + failed + pending <= 10_000) inbox = SnapshotInbox.manual({ passed, failed, pending });
  }
  if (!inbox) {
    say("Usage: node scripts/consult-preview.mjs [--counts PASSED FAILED PENDING | --recorded | --live]");
    return 2;
  }
  if (!interactive) {
    say("Local review requires an interactive terminal. Nothing was sent.");
    return 2;
  }

  const review = inbox.view();
  say("Private review · No agent, account or room connected.");
  say(review.source + " · " + new Date(review.observedAt).toISOString());
  if (record) say("Node test totals in this directory. Pending includes skipped, cancelled and TODO checks.");
  say(record ? "Did all the checks in this recorded run pass?" : review.question);
  say(review.summary);
  say("Type approve, decline, or cancel within 60 seconds.");
  return new Promise(resolve => {
    let done = false;
    let buffer = "";
    const timer = setInterval(finish, 250);
    function finish() {
      const state = inbox.view();
      if (done || state.phase === "pending" || state.phase === "running") return;
      done = true;
      clearInterval(timer);
      process.stdin.off("data", onData);
      process.stdin.off("end", stop);
      process.stdin.off("error", stop);
      process.off("SIGINT", stop);
      process.stdin.pause();
      if (record && state.phase === "ready") {
        try {
          const result = rule(record.passed, record.failed, record.pending);
          if (result && current() && inbox.view().phase === "ready") {
            say("Private numeric rule: " + result + " Current worker state is unknown.");
            return resolve(0);
          }
        } catch { /* Abort on unsupported evaluation, without a fallback. */ }
        inbox.cancel();
        say(blocked);
        return resolve(2);
      }
      say(state.answer ?? "Review " + state.phase + ". Nothing was sent.");
      resolve(state.phase === "ready" ? 0 : 1);
    }
    function stop() {
      inbox.cancel();
      finish();
    }
    function onData(chunk) {
      if (done) return;
      if (buffer.length + chunk.length > 32) return stop();
      buffer += chunk;
      if (!buffer.includes("\n")) return;
      const reply = buffer.replace(/\r?\n$/, "");
      buffer = "";
      if (reply === "cancel") return stop();
      if (inbox.view().phase !== "pending") return stop();
      if (reply === "decline") {
        inbox.decline();
        finish();
      } else if (reply === "approve") {
        if (record && !current()) return stop();
        say("Reviewing locally. Type cancel to stop.");
        inbox.approve(scope).then(finish, stop);
      } else stop();
    }
    process.stdin.setEncoding("utf8");
    process.stdin.on("data", onData);
    process.stdin.once("end", stop);
    process.stdin.once("error", stop);
    process.once("SIGINT", stop);
  });
}

process.exitCode = await main(process.argv.slice(2));
