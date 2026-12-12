// The companion owns neither room keys nor a send operation. Only a local
// owner can activate it. Relay messages are untrusted text, never commands.
import { randomBytes, timingSafeEqual } from "node:crypto";
import { createServer } from "node:http";
import { constants } from "node:fs";
import { lstat, open, realpath } from "node:fs/promises";
import { isAbsolute, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { validateProfile } from "./pigeon-profiles.mjs";

const defaultRoot = fileURLToPath(
  new URL("../apps/desktop/dist-relay", import.meta.url),
);
const maxBody = 8192;
const host = "127.0.0.1";

async function assets(root) {
  // Snapshot only the built entry and its direct assets before binding.
  // Never pass a request target to a filesystem API.
  root = resolve(root);
  if ((await lstat(root)).isSymbolicLink()) throw Error("Unsafe build root");
  root = await realpath(root);
  const files = new Map();
  let budget = 8 << 20;
  async function load(name, mime) {
    const path = join(root, name);
    const before = await lstat(path);
    if (
      !before.isFile() ||
      before.nlink !== 1 ||
      before.size > budget ||
      (await realpath(path)) !== path
    )
      throw Error("Unsafe build asset");
    const handle = await open(
      path,
      constants.O_RDONLY | (constants.O_NOFOLLOW ?? 0),
    );
    try {
      const stat = await handle.stat();
      if (
        !stat.isFile() ||
        stat.dev !== before.dev ||
        stat.ino !== before.ino ||
        stat.size > budget ||
        stat.nlink !== 1
      )
        throw Error("Changed asset");
      const bytes = Buffer.alloc(stat.size);
      const { bytesRead } = await handle.read(bytes);
      if (bytesRead !== bytes.length) throw Error("Incomplete asset");
      budget -= bytes.length;
      files.set("/" + name, { mime, bytes });
      return bytes;
    } finally {
      await handle.close();
    }
  }
  const entry = (
    await load("index.html", "text/html; charset=utf-8")
  ).toString();
  if (entry.includes("pigeon.svg")) await load("pigeon.svg", "image/svg+xml");
  for (const [, name] of entry.matchAll(
    /(?:src|href)="(?:\.\/|\/)?(assets\/[\w-]+\.(?:js|css))"/g,
  )) {
    if (!files.has("/" + name))
      await load(name, name.endsWith(".js") ? "text/javascript" : "text/css");
  }
  files.set("/", files.get("/index.html"));
  return files;
}

function validText(text, bytes) {
  return (
    typeof text === "string" &&
    text.trim() &&
    text.isWellFormed() &&
    Buffer.byteLength(text) <= bytes &&
    text.split("\n").length <= 16 &&
    !/[\p{Cc}\u061c\u200e\u200f\u2028-\u202e\u2066-\u2069]/u.test(
      text.replaceAll("\n", ""),
    )
  );
}

function shape(value, fields) {
  return (
    value &&
    typeof value === "object" &&
    !Array.isArray(value) &&
    Object.keys(value).length === fields.length &&
    fields.every((k) => Object.hasOwn(value, k))
  );
}

function consent(input) {
  if (input?.approved !== true || !validText(input.question, 1000))
    return false;
  const keys = ["question", "approved"];
  if (Object.hasOwn(input, "roomProfile")) {
    if (!input.roomProfile || Object.getPrototypeOf(input.roomProfile) !== Object.prototype)
      return false;
    keys.push("roomProfile");
  }
  if (Object.hasOwn(input, "sessionApproved")) {
    if (input.sessionApproved !== true) return false;
    keys.push("sessionApproved");
  }
  if (Object.hasOwn(input, "evidence") || Object.hasOwn(input, "evidenceApproved")) {
    if (input.evidenceApproved !== true ||
        !shape(input.evidence, ["passed", "failed", "skipped"]) ||
        !Object.values(input.evidence).every(n => Number.isInteger(n) && n >= 0 && n <= 999999)) return false;
    keys.push("evidence", "evidenceApproved");
  }
  return shape(input, keys);
}

async function readInput(req) {
  const chunks = [];
  let total = 0;
  for await (const chunk of req) {
    total += chunk.length;
    if (total > maxBody) throw Error();
    chunks.push(chunk);
  }
  return JSON.parse(
    new TextDecoder("utf-8", { fatal: true }).decode(Buffer.concat(chunks)),
  );
}

export async function startBridge({
  port = 0,
  executable,
  webRoot = defaultRoot,
  runProvider,
  timeoutMs = 90000,
  background,
  presenceOnly = false,
  makeReadTools,
  profile,
  provider = "codex",
}) {
  if (
    (!presenceOnly && !isAbsolute(executable ?? "")) ||
    !Number.isInteger(port) ||
    port < 0 ||
    port > 65535
  ) {
    throw Error("Expected absolute executable and valid port");
  }
  if (!presenceOnly && !runProvider) {
    const binary = await lstat(executable);
    if (!binary.isFile())
      throw Error("Use the real path to the Codex executable");
    if (provider !== "codex") throw Error("Provider draft route unavailable");
    runProvider = (await import("./pigeon-provider-run.mjs")).runPigeonProvider;
  }
  const files = await assets(webRoot);
  const capability = randomBytes(32).toString("base64url");
  let authority, origin, active;
  const recent = [];
  const backgroundRoutes = new Set(["/api/pigeon/arm", "/api/pigeon/disarm", "/api/pigeon/background"]);

  async function serve(req, res) {
    res.setHeader("Cache-Control", "no-store");
    res.setHeader("X-Content-Type-Options", "nosniff");
    res.setHeader("X-Frame-Options", "DENY");
    res.setHeader(
      "Content-Security-Policy",
      "frame-ancestors 'none'; base-uri 'none'; form-action 'none'",
    );
    res.setHeader("Referrer-Policy", "no-referrer");
    res.setHeader("Cross-Origin-Resource-Policy", "same-origin");
    res.setHeader("Cross-Origin-Opener-Policy", "same-origin");
    function reply(status, body) {
      if (res.destroyed || res.writableEnded) return;
      if (!req.complete) res.setHeader("Connection", "close");
      res.writeHead(status, { "Content-Type": "application/json" });
      res.end(
        JSON.stringify(typeof body === "string" ? { error: body } : body),
      );
    }
    const h = req.headers;
    if (
      h.host !== authority ||
      req.headersDistinct.host?.length !== 1 ||
      (h.origin !== undefined && h.origin !== origin)
    )
      return reply(403, "Not allowed");
    if (req.method === "GET" && files.has(req.url)) {
      const { mime, bytes } = files.get(req.url);
      res.writeHead(200, { "Content-Type": mime });
      return res.end(bytes);
    }
    if (req.method !== "POST" || (req.url !== "/api/pigeon/draft" && !backgroundRoutes.has(req.url)))
      return reply(404, "Not found");
    const token = h["x-pigeon-capability"] ?? "";
    if (
      h.origin !== origin ||
      (h["sec-fetch-site"] && h["sec-fetch-site"] !== "same-origin") ||
      !/^[\w-]{43}$/.test(token) ||
      !timingSafeEqual(Buffer.from(token), Buffer.from(capability))
    ) {
      return reply(403, "Check the activation code in your local terminal.");
    }
    if (
      h["content-type"] !== "application/json" ||
      h["content-encoding"] ||
      !Number.isSafeInteger(Number(h["content-length"])) ||
      Number(h["content-length"]) > maxBody
    )
      return reply(400, "Expected a small JSON request.");
    const input = await readInput(req).catch(() => null);
    if (res.destroyed) return;
    if (backgroundRoutes.has(req.url)) {
      if (!background) return reply(404, "Background status has not been enabled in your local companion.");
      try {
        if (req.url === "/api/pigeon/arm") {
          const keys = ["roomId", "ownerId", "memberIds", "approved"];
          if (input && Object.hasOwn(input, "clarify")) keys.push("clarify");
          if (!shape(input, keys) || input.approved !== true)
            return reply(400, "Approve the room and members first.");
          const result = background.enable({
            roomId: input.roomId, ownerId: input.ownerId, memberIds: input.memberIds,
            clarify: input.clarify,
          });
          return reply(200, { expiresAt: result.expiresAt });
        }
        if (req.url === "/api/pigeon/disarm") {
          if (!shape(input, [])) return reply(400, "Invalid pause");
          background.pause();
          return reply(200, { ok: true });
        }
        // Eligibility is supplied only by the trusted local relay UI after it
        // verifies the signed event and room. No remote endpoint owns this token.
        if (!shape(input, ["roomId", "authorId", "targetId", "id", "createdAt", "origin", "text"]))
          return reply(400, "Invalid status request");
        const text = await background.answer({ ...input, verified: true });
        return reply(200, { text: validText(text, 1024) ? text : null });
      } catch {
        return reply(400, "Background request refused.");
      }
    }
    if (presenceOnly) return reply(404, "Provider drafts are disabled.");
    if (input?.sessionApproved && !makeReadTools)
      return reply(403, "Session reads were not enabled on this local companion.");

    if (!consent(input))
      return reply(400, "Review the question and approve before generating.");
    let selectedProfile = profile;
    if (input.roomProfile) {
      try {
        if (provider !== "codex") throw Error();
        const override = input.roomProfile;
        const settings = { ...profile, ...override };
        if (Object.hasOwn(override, "model") && override.model !== profile?.model &&
            !Object.hasOwn(override, "effort")) delete settings.effort;
        selectedProfile = validateProfile(provider, settings);
      } catch {
        return reply(400, "Unsupported room profile. Check model, effort and reply settings.");
      }
    }
    if (res.destroyed) return;
    if (active) return reply(409, "Another draft is in progress.");
    const now = Date.now();
    while (recent.length && recent[0] <= now - 60000) recent.shift();
    if (recent.length >= 10)
      return reply(429, "Please wait before requesting another draft.");
    recent.push(now);
    const controller = (active = new AbortController());
    const { signal } = controller;
    const cancel = () => controller.abort();
    const timer = setTimeout(cancel, timeoutMs);
    res.once("close", cancel);
    try {
      const stopped = new Promise((_, reject) =>
        signal.addEventListener("abort", () => reject(Error()), { once: true }),
      );
      const result = await Promise.race([
        stopped,
        runProvider({
          executable,
          question: input.question,
          evidence: input.evidence,
          profile: selectedProfile,
          readTools: input.sessionApproved ? makeReadTools() : undefined,
          signal,
        }),
      ]);
      if (
        signal.aborted ||
        result.provider !== provider ||
        !validText(result.text, 4096)
      )
        throw Error();
      reply(200, { draft: result.text });
    } catch {
      if (signal.aborted) reply(504, "Draft timed out. Try again.");
      else reply(502, "No usable draft. Check the local provider setup.");
    } finally {
      clearTimeout(timer);
      res.off("close", cancel);
      active = undefined;
    }
  }
  const server = createServer(
    {
      maxHeaderSize: 8192,
      requestTimeout: 10000,
      headersTimeout: 5000,
      connectionsCheckingInterval: 1000,
    },
    (req, res) => {
      serve(req, res).catch(() => res.destroy());
    },
  );
  server.maxConnections = 64;
  server.setTimeout(120000);
  await new Promise((ok, fail) => {
    server.once("error", fail);
    server.listen(port, host, () => {
      authority = host + ":" + server.address().port;
      origin = "http://" + authority;
      ok();
    });
  });
  return {
    origin,
    capability,
    close: async () => {
      active?.abort();
      background?.pause();
      await new Promise((done) => {
        server.close(done);
        server.closeAllConnections();
      });
    },
  };
}

if (import.meta.main) {
  try {
    if (!process.stdout.isTTY) throw Error();
    const args = process.argv.slice(2), settings = new Map();
    const supported = new Set(["--port", "--codex", "--project", "--observe", "--model", "--effort", "--summary", "--verbosity", "--share-check-counts", "--allow-draft-reads"]);
    if (args.length % 2) throw Error();
    for (let i = 0; i < args.length; i += 2) {
      const [flag, value] = [args[i], args[i+1]];
      if (!supported.has(flag) || settings.has(flag) || !value || value.startsWith("--")) throw Error();
      settings.set(flag, value);
    }
    const port = settings.get("--port"), executable = settings.get("--codex");
    const project = settings.get("--project"), observed = settings.get("--observe");
    const model = settings.get("--model"), effort = settings.get("--effort");
    const summary = settings.get("--summary"), verbosity = settings.get("--verbosity");
    const shareChecks = settings.get("--share-check-counts");
    const allowDraftReads = settings.get("--allow-draft-reads");
    if (!/^\d{1,5}$/.test(port ?? "") || (!executable && !project) ||
        (!!project !== !!observed) || (observed && !["codex","claude","agy"].includes(observed)) ||
        ((model || effort || summary || verbosity) && !executable) || (shareChecks && (shareChecks !== "yes" || !project)) ||
        (allowDraftReads && (allowDraftReads !== "yes" || !project || !executable))) throw Error();
    let background, profile, makeReadTools;
    if (project) {
      if (!isAbsolute(project) || await realpath(project) !== project ||
          !(await lstat(project)).isDirectory()) throw Error();
      const { createBackgroundPolicy } = await import("./pigeon-background.mjs");
      const { selectSession } = await import("./pigeon-session-catalog.mjs");
      background = createBackgroundPolicy({
        workspace: project,
        lookup: async ({intent}) => {
          if (intent !== "tests") return selectSession({project, provider: observed});
          if (!shareChecks || await realpath(project) !== project) return null;
          const { readRecord } = await import("./consult-record.mjs");
          const { observedAt, passed, failed, pending } = readRecord(project);
          return { authorized: true, workspace: project, observedAt, passed, failed, pending };
        },
      });
    }
    if (allowDraftReads) {
      const { createReadTools } = await import("./pigeon-read-tools.mjs");
      makeReadTools = () => createReadTools({project, provider: observed});
    }
    if (model || effort || summary || verbosity) {
      profile = validateProfile("codex", {
        ...(model && {model}), ...(effort && {effort}),
        ...(summary && {summary}), ...(verbosity && {verbosity}),
      });
    }
    const bridge = await startBridge({ port: Number(port), executable, background, presenceOnly: !executable, profile, makeReadTools });
    console.log(
      "Open",
      bridge.origin,
      "locally. Never share this private activation code:",
      bridge.capability,
    );
    for (const sig of ["SIGINT", "SIGTERM"])
      process.once(sig, () => void bridge.close());
  } catch {
    console.error(
      "Use --port 4317 and either --codex /absolute/path/to/codex or --project /absolute/project --observe codex|claude|agy (or both).",
    );
    process.exitCode = 1;
  }
}
