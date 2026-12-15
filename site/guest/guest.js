// Nothing in the hash is sent to the static origin or saved to browser storage.
const fragment = location.hash;
if (fragment) history.replaceState(null, "", location.pathname);
const $ = id => document.getElementById(id);
const status = text => { $("status").textContent = text; };
const link = "https://moneytosms.github.io/pigeon/guest/" + fragment;

if (window.top !== window || !isSecureContext) {
  status("Open the invitation in a secure browser tab.");
} else if (/^#[A-Za-z0-9_-]{1,700}$/.test(fragment)) {
  start().catch(() => status("The guest could not start. Check the invitation and allow session storage."));
}

async function start() {
  status("Opening your invitation…");
  const {default: init, Guest} = await import("./pkg/pigeon.js");
  await init();
  // Use distinct keys for distinct links, including on shared devices.
  const scope = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(fragment));
  const slot = "pigeon.guest.v1." + Array.from(new Uint8Array(scope)).join(".");
  const stored = sessionStorage.getItem(slot);
  const seed = stored
    ? Uint8Array.from(atob(stored), c => c.charCodeAt(0))
    : crypto.getRandomValues(new Uint8Array(32));
  let check;
  try {
    check = new Guest(link, "Browser guest", seed);
  } catch (e) {
    // An invitation from a newer Pigeon says so instead of looking broken.
    if (typeof e === "string" && e.startsWith("This invitation needs a newer Pigeon")) return status(e);
    throw e;
  }
  check.free();

  $("join").hidden = false;
  status("The host must approve you before you can read or send messages.");
  $("join").onsubmit = e => {
    e.preventDefault();
    let guest;
    try {
      guest = new Guest(link, $("name").value.trim(), seed);
      sessionStorage.setItem(slot, btoa(String.fromCharCode(...seed)));
    } catch {
      guest?.free();
      status("Check your display name and allow session storage.");
      return;
    }
    seed.fill(0);
    $("join").hidden = true;
    $("leave").hidden = false;
    chat(guest, slot);
  };
}

function chat(guest, slot) {
  const me = guest.id();
  const list = $("messages");
  const recipient = $("recipient");
  const input = $("text");
  let active = true, busy = false, timer, retry = 1000, outbox = null, acceptedByClient = false;
  let previousRoster = "";

  // Keep the browser identity when only a version update stands in the way,
  // so opening the same link again resumes the same membership.
  function stop(message, keep = false) {
    active = false;
    clearTimeout(timer);
    if (!busy) guest.free();
    if (!keep) sessionStorage.removeItem(slot);
    $("conversation").hidden = true;
    $("leave").hidden = true;
    list.replaceChildren();
    input.value = "";
    status(message);
  }
  $("leave").onclick = () => stop("Disconnected. Ask the host for a new link to return.");

  function render({name, members, events}) {
    $("welcome").hidden = true;
    $("conversation").hidden = false;
    $("room").textContent = name;
    const key = JSON.stringify(members);
    if (key !== previousRoster) {
      previousRoster = key;
      const previous = recipient.value;
      recipient.replaceChildren(new Option("Chat only", ""));
      const labels = [];
      for (const p of members) {
        const label = p.name + (p.id === me ? " (you)" : p.guest ? " (guest)" : "");
        labels.push(label + (p.online ? "" : " · offline"));
        if (!p.guest && p.id !== me) {
          recipient.add(new Option("Ask @" + p.name + " · " + p.id.slice(0, 6), p.id));
        }
      }
      if (members.some(p => !p.guest && p.id === previous)) recipient.value = previous;
      $("people").textContent = labels.join("    /    ");
    }
    const bottom = list.scrollHeight - list.scrollTop - list.clientHeight < 44;
    for (const [, {message: m}] of events) {
      const li = document.createElement("li");
      const author = document.createElement("strong");
      const person = members.find(p => p.id === m.target);
      const suffix = m.kind === "pigeon" ? " · Pigeon" : m.target ? " → @" + (person?.name || m.target.slice(0, 6)) : "";
      author.textContent = m.name + (m.author === me ? " (you)" : "") + suffix;
      li.classList.toggle("mine", m.author === me);
      if (m.kind === "ask_status") {
        li.classList.add("status");
        li.textContent = m.name + "’s Pigeon " + (m.text === "declined" ? "declined the request." : "couldn’t answer.");
      } else {
        li.append(author, document.createTextNode(m.text));
      }
      list.append(li);
      if (list.childElementCount > 500) list.firstElementChild.remove();
    }
    if (bottom) list.scrollTop = list.scrollHeight;
  }

  function enableInput() {
    outbox = null;
    acceptedByClient = false;
    input.disabled = recipient.disabled = $("send").disabled = false;
    input.focus();
  }
  async function poll() {
    if (busy || !active) return;
    busy = true;
    let delay = 800;
    try {
      if (outbox && !acceptedByClient) {
        try {
          guest.enqueue(outbox.text, outbox.target || undefined);
          acceptedByClient = true;
        } catch {
          enableInput();
          status("Check your recipient and use at most 16 lines and 4096 bytes.");
          return;
        }
      }
      const reply = JSON.parse(await guest.poll());
      if (!active) return;
      retry = 1000;
      switch (reply.status) {
        case "declined": return stop("This link was used, replaced or declined. Ask the host for a new invitation.");
        case "removed": return stop("The host removed you from this room.");
        case "pending": status("Waiting for the host to approve you…"); break;
        case "update_required":
          return stop("This room needs a newer Pigeon. Open your invitation link again to load the latest version.", true);
        case "protocol_mismatch":
          return stop("The host’s Pigeon is a different version. Ask them to update Pigeon, then open your invitation link again.", true);
        case "rejected":
          enableInput();
          status("The host could not accept this message. Check the recipient.");
          break;
        case "open":
          render(reply);
          if (reply.accepted) {
            input.value = "";
            recipient.value = "";
            enableInput();
          }
          status(outbox ? "Sending…" : "Connected through an encrypted relay · Shift + Enter for a new line");
          if (reply.events.length === 16 || outbox) delay = 100;
          break;
      }
    } catch {
      if (!active) return;
      status(outbox ? "Reconnecting. Keep this tab open to retry delivery." : "Host unreachable. Reconnecting…");
      delay = retry;
      retry = Math.min(10000, retry * 2);
    } finally {
      busy = false;
      if (active) timer = setTimeout(poll, delay);
      else guest.free();
    }
  }
  input.onkeydown = e => {
    if (e.key === "Enter" && !e.shiftKey && !e.isComposing) {
      e.preventDefault();
      $("compose").requestSubmit();
    }
  };
  $("compose").onsubmit = e => {
    e.preventDefault();
    if (!input.value.trim() || outbox || !active) return;
    outbox = { text: input.value, target: recipient.value };
    input.disabled = recipient.disabled = $("send").disabled = true;
    status("Sending…");
    clearTimeout(timer);
    void poll();
  };
  status("Connecting to the room host…");
  void poll();
}
