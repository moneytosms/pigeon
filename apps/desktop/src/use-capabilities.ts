import { useEffect, useState } from "react";
import { detect, NONE, sameCapabilities, type Capabilities } from "./capabilities.ts";
import type { API } from "./view-api.ts";

// Probe once the daemon answers, after every reconnect and once a minute,
// since a restarted daemon may be a newer one.
export function useCapabilities(api: API, connected: boolean): Capabilities {
  const [found, set] = useState<Capabilities>(NONE);
  useEffect(() => {
    if (!connected) return;
    let live = true;
    const probe = () =>
      void detect(api).then((next) => {
        if (live) set((prev) => (sameCapabilities(prev, next) ? prev : next));
      });
    probe();
    const timer = setInterval(probe, 60_000);
    return () => {
      live = false;
      clearInterval(timer);
    };
  }, [api, connected]);
  return found;
}
