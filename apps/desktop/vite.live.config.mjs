// Separate from both the static sample and the privileged native window.
import { fileURLToPath } from "node:url";
const here = (path) => fileURLToPath(new URL(path, import.meta.url));
export default {
  root: here("./live/"),
  publicDir: here("./public/"),
  build: { outDir: here("./dist-live/"), emptyOutDir: true },
};
