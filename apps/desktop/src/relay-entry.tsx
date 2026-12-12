// Relay entry. Only opt-in companion builds can reach their own loopback bridge.
import { createRoot } from "react-dom/client";
import { Live, inviteMode } from "./live.tsx";
import { startRelay } from "./relay.ts";
import { validRelayOrigin } from "./relay-origin.ts";
import { Carrier } from "./carrier.tsx";

declare const __PIGEON_RELAY__: string;
const endpoint = __PIGEON_RELAY__;

function takeInvite(): string | null {
  const { hash, origin, pathname, search, username, password } = new URL(
    location.href,
  );
  // Keep the static app's mount point. Never hand a secret to a router,
  // storage layer or analytics. An invite does not initiate a connection.
  if (hash || search) history.replaceState(null, "", origin + pathname);
  if (username || password || search || window.top !== window) return null;
  if (!hash) return "";
  if (hash.length !== 189 || !hash.startsWith("#join=")) return null;
  const value = hash.slice(6);
  return inviteMode(value) === "Relay room" ? value : null;
}
let invitation = takeInvite();
window.addEventListener("hashchange", () => {
  if (location.hash || location.search)
    history.replaceState(null, "", location.origin + location.pathname);
});

const ready =
  validRelayOrigin(endpoint, location.origin, __PIGEON_COMPANION__) &&
  window.isSecureContext;
const root = createRoot(document.getElementById("root")!);
if (ready && invitation !== null) {
  root.render(
    <Live
      relayOrigin={endpoint}
      takeCode={() => {
        const value = invitation ?? "";
        invitation = "";
        return value;
      }}
      startSession={() => (role, code, notify, name, humanOnly) =>
        startRelay(role, code, notify, endpoint, name, humanOnly)
      }
    />,
  );
} else {
  invitation = null;
  root.render(
    <div className="app paired live">
      <main className="pair-welcome">
        <div className="pair-intro">
          <div className="pair-brand">
            <Carrier labelled /> Pigeon
          </div>
          <h1>{ready ? "Check the invitation" : "Relay unavailable"}</h1>
          <p>
            {ready
              ? "Open the app without any invite in the URL, or ask the host for a fresh link."
              : "This preview needs an approved relay on a separate origin. No connection was made."}
          </p>
          {ready && window.top === window && (
            <button type="button" onClick={() => location.reload()}>
              Start over
            </button>
          )}
        </div>
      </main>
    </div>,
  );
}
