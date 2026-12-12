// No upload or network connection. The operator pins one public, non-secret
// endpoint. Omission produces an inert build; malformed endpoints fail closed.
import { fileURLToPath } from "node:url";
import { validRelayOrigin } from "./src/relay-origin.ts";
const here = (path) => fileURLToPath(new URL(path, import.meta.url));
export default () => {
  const origin = process.env.VITE_PIGEON_RELAY_ORIGIN ?? "";
  const companion = process.env.VITE_PIGEON_COMPANION === "1";
  if (companion && !origin) throw Error("Companion mode needs an explicitly configured relay.");
  if (origin && !validRelayOrigin(origin)) {
    throw Error(
      "Set VITE_PIGEON_RELAY_ORIGIN to one exact HTTPS origin, without a path.",
    );
  }
  return {
    root: here("./relay/"),
    publicDir: here("./public/"),
    base: "./",
    envDir: false,
    define: {
      __PIGEON_RELAY__: JSON.stringify(origin),
      __PIGEON_COMPANION__: JSON.stringify(companion),
    },
    build: { outDir: here("./dist-relay/"), emptyOutDir: true },
    plugins: [
      {
        name: "pigeon-pin-relay",
        transformIndexHtml(html) {
          const deny = "connect-src 'none'";
          if (!html.includes(deny)) throw Error("Missing relay CSP");
          const destinations = [companion ? "'self'" : "", origin].filter(Boolean);
        return destinations.length
          ? html.replace(deny, "connect-src " + destinations.join(" "))
          : html;
        },
      },
    ],
  };
};
