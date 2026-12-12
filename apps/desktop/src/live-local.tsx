import { createRoot } from "react-dom/client";
import { Live, inviteMode } from "./live.tsx";
import { startRtc } from "./rtc.ts";
import { startHosted } from "./hosted.ts";

// Never ask the server to interpret a secret, including on refresh. A link
// fills the form only; opening it does not consume the one-use invitation.
function takeInvite(): string | null {
  const { hash, origin, pathname, search, username, password } = new URL(
    location.href,
  );
  if (hash || search) history.replaceState(null, "", "/");
  if (
    !/^http:\/\/127\.0\.0\.1:\d{1,5}$/.test(origin) ||
    window.top !== window ||
    username ||
    password ||
    search ||
    pathname !== "/"
  )
    return null;
  if (!hash) return "";
  if (hash.length > 189 || !hash.startsWith("#join=")) return null;
  const code = hash.slice(6);
  const mode = inviteMode(code);
  return mode === "Tab room" || mode === "Server room" ? code : null;
}
let invitation = takeInvite();
window.addEventListener("hashchange", () => {
  if (location.hash) history.replaceState(null, "", "/");
});
createRoot(document.getElementById("root")!).render(
  invitation !== null ? (
    <Live
      takeCode={() => {
        const value = invitation ?? "";
        invitation = "";
        return value;
      }}
      startSession={(mode) => (mode === "Tab room" ? startRtc : startHosted)}
    />
  ) : (
    <p>
      Check the invitation or open the local service without any invite in the
      URL.
    </p>
  ),
);
