// Without JavaScript the installation links scroll to fully visible instructions.
const routes = Array.from(document.querySelectorAll(".choices a"));
function selectRoute(route) {
  for (const link of routes) {
    const active = route === link;
    if (active) link.setAttribute("aria-current", "true");
    else link.removeAttribute("aria-current");
    document.getElementById(link.getAttribute("aria-controls")).hidden = !active;
  }
}
if (routes.length) {
  const sync = () => selectRoute(routes.find(link => link.hash === location.hash) || routes[0]);
  sync();
  window.addEventListener("hashchange", sync);
  for (const link of routes) link.addEventListener("click", event => {
    if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
    event.preventDefault();
    selectRoute(link);
    history.replaceState(null, "", link.hash);
  });
}
if (navigator.clipboard && window.isSecureContext) {
  for (const block of document.querySelectorAll("pre")) {
    const copy = document.createElement("button");
    copy.textContent = "Copy";
    copy.setAttribute("aria-live", "polite");
    copy.addEventListener("click", async () => {
      try {
        await navigator.clipboard.writeText(block.querySelector("code").textContent);
        copy.textContent = "Copied!";
      } catch {
        copy.textContent = "Select to copy";
      }
      setTimeout(() => { copy.textContent = "Copy"; }, 2200);
    });
    block.prepend(copy);
  }
}
for (const film of document.querySelectorAll(".cinema video")) {
  const cinema = film.closest(".cinema");
  const download = cinema.nextElementSibling && cinema.nextElementSibling.querySelector(".download");
  function unavailable() {
    film.hidden = true;
    cinema.querySelector(".fallback").hidden = false;
    if (download) download.hidden = true;
  }
  film.addEventListener("error", unavailable);
  const sources = [...film.querySelectorAll("source")];
  let failures = 0;
  for (const source of sources) {
    source.addEventListener("error", () => {
      if (++failures === sources.length) unavailable();
    });
  }
  if (film.error) unavailable();
}
