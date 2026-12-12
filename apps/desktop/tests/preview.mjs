// Serve only the built desktop fixture for as long as this smoke run lives.
import { preview } from "vite";
import { fileURLToPath } from "node:url";
const server = await preview({
  root: fileURLToPath(new URL("../", import.meta.url)),
  preview: { host: "127.0.0.1", port: 4203, strictPort: true, open: false },
});
try {
  const { default: run } = await import("./smoke.cjs");
  await run;
} finally {
  await server.close();
}
