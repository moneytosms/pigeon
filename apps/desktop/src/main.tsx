import { useState, useEffect, useRef, type ReactNode } from "react";
import { createRoot } from "react-dom/client";
import {
  CircleHelp,
  Hash,
  Users,
  Pin,
  Plus,
  Search,
  Settings,
  X,
  ChevronDown,
  Command,
} from "lucide-react";
import {
  demo,
  empty,
  allowed,
  me,
  type Draft,
  type Room,
  type Channel,
  type ChatAdapter,
} from "./model.ts";
import { Avatar, Timeline } from "./timeline.tsx";
import { Carrier } from "./carrier.tsx";
import { DemoGuide } from "./demo-guide.tsx";
import { ProviderGuide } from "./provider-guide.tsx";
import { Composer } from "./composer.tsx";
import "./style.css";
import { takeSnapshot } from "./snapshot.ts";
import { SnapshotView } from "./snapshot-view.tsx";
import { Paired } from "./paired.tsx";
import { paired } from "./pair.ts";

type Panel =
  | "Demo guide"
  | "Settings"
  | "New room"
  | "Channels"
  | "Members"
  | "Quick switch"
  | "Search"
  | "Pins"
  | "Channel details";
function Modal({
  name,
  close,
  children,
}: {
  name: string;
  close: () => void;
  children: ReactNode;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const el = ref.current!;
    el.showModal();
    (el.querySelector("input") ?? el.querySelector("button"))?.focus();
    return () => el.close();
  }, []);
  return (
    <dialog ref={ref} onCancel={close} aria-label={name}>
      <header>
        <h2>{name}</h2>
        <button aria-label="Close" onClick={close}>
          <X />
        </button>
      </header>
      {children}
    </dialog>
  );
}
function useNarrow() {
  const [narrow, set] = useState(innerWidth < 1280);
  useEffect(() => {
    const f = () => set(innerWidth < 1280);
    window.addEventListener("resize", f);
    return () => window.removeEventListener("resize", f);
  }, []);
  return narrow;
}
function App({ api }: { api: ChatAdapter }) {
  const [rooms, refresh] = useState(() => api.rooms());
  const [active, navigate] = useState(rooms[0].channels[2].id);
  const room = rooms.find((r) => r.channels.some((c) => c.id === active))!;
  const channel = room.channels.find((c) => c.id === active)!;
  const [panel, open] = useState<Panel | null>(null);
  const [term, search] = useState("");
  const [drafts, save] = useState<Record<string, Draft>>({});
  const [focus, target] = useState<{ id: string } | null>(null);
  const [light, setLight] = useState(false),
    [paper, setPaper] = useState(false),
    [compact, setCompact] = useState(false),
    [enter, setEnter] = useState(true);
  const [roster, toggle] = useState(true);
  const [error, warn] = useState(""),
    [notice, announce] = useState("");
  const narrow = useNarrow();
  const draft = drafts[active] ?? empty;
  const parent = channel.messages.find((m) => m.id === draft.replyTo);
  function update(value: Draft) {
    save({ ...drafts, [active]: value });
  }
  function modal(value: Panel | null) {
    search("");
    warn("");
    open(value);
  }
  function jump(c: Channel) {
    navigate(c.id);
    modal(null);
    target(null);
    requestAnimationFrame(() => document.getElementById("draft")?.focus());
  }
  function send() {
    if (!allowed(draft.body)) return;
    try {
      api.post(room.id, active, draft);
      announce(
        "Message added locally to " +
          channel.name +
          ". " +
          (channel.messages.length + 1) +
          " messages.",
      );
      refresh(api.rooms());
      update(empty);
      target(null);
      warn("");
      document.getElementById("draft")?.focus();
    } catch (e) {
      warn(String(e));
    }
  }
  useEffect(() => {
    function keys(e: KeyboardEvent) {
      if (panel || e.isComposing || e.defaultPrevented) return;
      if (e.ctrlKey || e.metaKey) {
        const action = (
          { k: "Quick switch", f: "Search", ",": "Settings", "/": "Demo guide" } as Record<
            string,
            Panel
          >
        )[e.key.toLowerCase()];
        if (action) {
          e.preventDefault();
          modal(action);
        }
      }
      if (e.altKey && ["ArrowUp", "ArrowDown"].includes(e.key)) {
        e.preventDefault();
        const all = room.channels;
        jump(
          all[
            (all.indexOf(channel) +
              all.length +
              (e.key === "ArrowUp" ? -1 : 1)) %
              all.length
          ],
        );
      }
    }
    window.addEventListener("keydown", keys);
    return () => window.removeEventListener("keydown", keys);
  }, [panel, room, channel]);
  function launch(label: Panel, icon: ReactNode) {
    return (
      <button aria-label={label} title={label} onClick={() => modal(label)}>
        {icon}
      </button>
    );
  }
  function roomButton(r: Room) {
    return (
      <button
        key={r.id}
        aria-label={r.name}
        title={r.name}
        aria-current={room.id === r.id}
        onClick={() => jump(r.channels[0])}
      >
        {r.name
          .split(/\s+|(?=[A-Z])/)
          .map((x) => x[0])
          .join("")
          .slice(0, 2)
          .toUpperCase()}
      </button>
    );
  }
  const nav = (
    <>
      <nav aria-label="Rooms" className="rail">
        <Carrier labelled />
        {rooms.map(roomButton)}
        {launch("New room", <Plus />)}
      </nav>
      <aside className="channels">
        <div className="room">
          <strong>{room.name}</strong>
          <small>{browserOnly ? "Browser demo · Sample room" : "Local demo"}</small>
        </div>
        <div className="tree">
          <button className="switch" onClick={() => modal("Quick switch")}>
            <Search />
            Find a channel
            <kbd>
              <Command /> K
            </kbd>
          </button>
          {["Project", "Team"].map((group) => (
            <details key={group} open>
              <summary>
                <ChevronDown />
                {group}
              </summary>
              {room.channels
                .filter((c) => c.category === group)
                .map((c) => (
                  <button
                    key={c.id}
                    aria-current={c.id === active}
                    onClick={() => jump(c)}
                  >
                    <Hash />
                    {c.name}
                  </button>
                ))}
            </details>
          ))}
        </div>
        <footer>
          <Avatar person={me} />
          <div>
            <strong>You</strong>
            <small>Pigeon paused</small>
          </div>
          {launch("Settings", <Settings />)}
        </footer>
      </aside>
    </>
  );
  const members = (
    <>
      <h3>Members · {room.members.length}</h3>
      {room.members.map((m) => (
        <div className="person" key={m.id}>
          <Avatar person={m} />
          <div>
            <strong>{m.name}</strong>
            <small>{m.id === me.id ? "Pigeon paused" : "Sample member"}</small>
          </div>
        </div>
      ))}
    </>
  );
  const matches = (body: string) =>
    body.toLowerCase().includes(term.trim().toLowerCase());
  const results =
    panel !== "Search" && panel !== "Pins"
      ? []
      : channel.messages
          .filter((m) => (panel === "Pins" ? m.pinned : matches(m.body)))
          .reverse();
  return (
    <div
      className={["app", paper ? "paper" : light ? "light" : "", compact ? "compact" : ""].join(" ")}
    >
      <div className="nav">{nav}</div>
      <main>
        <span className="sr" role="status">
          {notice}
        </span>
        <header className="bar">
          <div className="mobile">{launch("Channels", <><Carrier /><ChevronDown aria-hidden /></>)}</div>
          <button
            className="topic"
            aria-label="Channel details"
            onClick={() => modal("Channel details")}
          >
            <Hash />
            <h1>{channel.name}</h1>
            <span>{channel.topic}</span>
          </button>
          {launch("Search", <Search />)}
          {launch("Pins", <Pin />)}
          <button
            aria-label="Members"
            title="Members"
            aria-pressed={!narrow && roster}
            onClick={() => (narrow ? modal("Members") : toggle(!roster))}
          >
            <Users />
          </button>
          <button
            id="demo-help"
            aria-label="Demo guide"
            aria-keyshortcuts="Control+/ Meta+/"
            title="Demo guide (Ctrl / ⌘ + /)"
            onClick={() => modal("Demo guide")}
          >
            <CircleHelp aria-hidden />
            <span><span className="guide-prefix">Demo </span>guide</span>
          </button>
        </header>
        <Timeline
          channel={channel}
          members={room.members}
          key={active}
          target={focus}
          reply={(id) => {
            update({ ...draft, replyTo: id });
            document.getElementById("draft")?.focus();
          }}
          pin={(id) => {
            api.togglePin(room.id, active, id);
            refresh(api.rooms());
          }}
        />
        {error && !panel && <div role="alert">{error}</div>}
        <Composer
          key={"compose" + active}
          name={channel.name}
          members={room.members}
          draft={draft}
          update={update}
          send={send}
          enter={enter}
          reply={
            parent &&
            room.members.find((m) => m.id === parent.author)?.name +
              (parent.origin === "pigeon" ? " · pigeon" : "") +
              ": " +
              parent.body
          }
        />
      </main>
      {!narrow && roster && <aside className="members">{members}</aside>}
      {panel === "Demo guide" && (
        <DemoGuide sendOnEnter={enter} close={() => modal(null)} />
      )}
      {panel && panel !== "Demo guide" && (
        <Modal key={panel} name={panel} close={() => modal(null)}>
          {panel === "Channels" && <div className="drawer">{nav}</div>}
          {panel === "Members" && members}
          {panel === "Channel details" && (
            <>
              <h3>#{channel.name}</h3>
              <p>{channel.topic}</p>
              <small>
                {room.name} · Local demo only. No linked repositories.
              </small>
            </>
          )}
          {panel === "Settings" && (
            <>
              <button aria-label="Open demo guide" onClick={() => modal("Demo guide")}>
                <CircleHelp aria-hidden /> Open demo guide
                <kbd>Ctrl / ⌘ + /</kbd>
              </button>
              <h3>Appearance</h3>
              <label>
                <input
                  type="checkbox"
                  checked={light && !paper}
                  onChange={(event) => { setPaper(false); setLight(event.currentTarget.checked); }}
                />
                Light theme
              </label>
              <label>
                <input
                  type="checkbox"
                  checked={paper}
                  onChange={(event) => { setLight(false); setPaper(event.currentTarget.checked); }}
                />
                Paper theme
              </label>
              <label>
                <input
                  type="checkbox"
                  checked={compact}
                  onChange={() => setCompact(!compact)}
                />
                Compact messages
              </label>
              <label>
                <input
                  type="checkbox"
                  checked={enter}
                  onChange={() => setEnter(!enter)}
                />
                Send on Enter
              </label>
              <small>
                Shift + Enter inserts a line. Ctrl / ⌘ + Enter always sends.
              </small>
              <ProviderGuide />
            </>
          )}
          {panel === "New room" && (
            <form
              onSubmit={(e) => {
                e.preventDefault();
                try {
                  const r = api.createRoom(term);
                  refresh(api.rooms());
                  jump(r.channels[0]);
                } catch (e) {
                  warn(String(e));
                }
              }}
            >
              <p>
                Local practice room. Only you can see it, until the page
                reloads.
              </p>
              <input
                aria-label="Room name"
                placeholder="Room name"
                maxLength={48}
                value={term}
                onChange={(e) => search(e.target.value)}
              />
              <button className="primary" disabled={!term.trim()}>
                Create room
              </button>
            </form>
          )}
          {(panel === "Quick switch" || panel === "Search") && (
            <input
              type="search"
              aria-label={panel}
              placeholder={
                panel === "Search"
                  ? "Search #" + channel.name
                  : "Find a room, channel or topic"
              }
              value={term}
              onChange={(e) => search(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter")
                  e.currentTarget
                    .closest("dialog")
                    ?.querySelector<HTMLButtonElement>(".result")
                    ?.click();
              }}
            />
          )}
          {panel === "Quick switch" &&
            rooms.map((r) =>
              r.channels
                .filter((c) => matches([r.name, c.name, c.topic].join(" ")))
                .map((c) => (
                  <button className="result" key={c.id} onClick={() => jump(c)}>
                    #{c.name}
                    <small>{r.name}</small>
                  </button>
                )),
            )}
          {(panel === "Search" || panel === "Pins") && (
            <>
              {!results.length ? (
                <p>
                  {panel === "Pins"
                    ? "No pins here yet."
                    : "No matching messages."}
                </p>
              ) : (
                results.slice(0, 100).map((m) => (
                  <button
                    key={m.id}
                    className="result"
                    onClick={() => {
                      modal(null);
                      target({ id: m.id });
                    }}
                  >
                    <small>
                      {room.members.find((p) => p.id === m.author)?.name}
                      {m.origin === "pigeon" ? " · pigeon" : ""}
                    </small>
                    {m.body.slice(0, 180)}
                  </button>
                ))
              )}
              {results.length > 100 && (
                <small>Showing the latest 100 results.</small>
              )}
            </>
          )}
          {error && <div role="alert">{error}</div>}
        </Modal>
      )}
    </div>
  );
}
// The portable static build has no native startup paths, even in a webview.
const browserOnly = import.meta.env.MODE === "browser";
const snapshot = browserOnly ? undefined : takeSnapshot();
createRoot(document.getElementById("root")!).render(
  snapshot !== undefined ? (
    <SnapshotView data={snapshot} />
  ) : !browserOnly && paired ? (
    <Paired />
  ) : (
    <App api={demo()} />
  ),
);
