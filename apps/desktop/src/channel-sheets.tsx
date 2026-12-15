// Owner sheets for channels: add, rename, reorder and archive; topic and
// context; pinned messages. Host-only actions; the daemon checks again.
import { useEffect, useState } from "react";
import {
  Archive,
  ArchiveRestore,
  ArrowDown,
  ArrowUp,
  Check,
  Pencil,
  PinOff,
  Plus,
  X,
} from "lucide-react";
import {
  channelError,
  cleanChannelName,
  CONTEXT_FIELDS,
  groupChannels,
  moveTarget,
  validCategory,
  validChannelName,
  validNote,
  type Channel,
  type ChannelList,
  type ContextField,
} from "./channels.ts";
import { errorCode } from "./capabilities.ts";
import { time, type API, type Message, type Request } from "./view-api.ts";

function useAction(api: API, done: () => void) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  async function act(request: Request, after?: () => void) {
    if (busy) return false;
    setBusy(true);
    setError("");
    try {
      await api(request);
      after?.();
      done();
      return true;
    } catch (e) {
      setError(channelError(errorCode(e)));
      return false;
    } finally {
      setBusy(false);
    }
  }
  return { busy, error, act };
}

function ChannelRow({
  channel,
  list,
  busy,
  act,
}: {
  channel: Channel;
  list: ChannelList;
  busy: boolean;
  act: (request: Request, after?: () => void) => Promise<boolean>;
}) {
  const [editing, edit] = useState(false);
  const [name, rename] = useState(channel.name);
  const [category, recategorize] = useState(channel.category ?? "");
  const room = list.room;
  const up = moveTarget(list.channels, channel.id, -1);
  const down = moveTarget(list.channels, channel.id, 1);
  const label = "#" + channel.name;
  if (editing) {
    const clean = cleanChannelName(name);
    const cat = category.trim();
    const ok = validChannelName(clean) && validCategory(cat);
    return (
      <li>
        <form
          className="channel-edit"
          onSubmit={async (e) => {
            e.preventDefault();
            if (!ok) return;
            let fine = true;
            if (clean !== channel.name)
              fine = await act({ op: "channel_rename", room, channel: channel.id, name: clean });
            if (fine && cat !== (channel.category ?? ""))
              fine = await act({ op: "channel_move", room, channel: channel.id, category: cat });
            if (fine) edit(false);
          }}
        >
          <label>
            Name
            <input
              autoFocus
              required
              maxLength={33}
              autoComplete="off"
              value={name}
              onChange={(e) => rename(e.target.value)}
            />
          </label>
          <label>
            Category
            <input
              maxLength={40}
              autoComplete="off"
              list="channel-categories"
              value={category}
              onChange={(e) => recategorize(e.target.value)}
              placeholder="None"
            />
          </label>
          <div className="row">
            <button type="button" onClick={() => edit(false)}>
              <X />
              Cancel
            </button>
            <button className="primary" disabled={busy || !ok}>
              <Check />
              Save
            </button>
          </div>
        </form>
      </li>
    );
  }
  return (
    <li className="row channel-row">
      <span className="grow">
        <strong dir="auto">{label}</strong>
        {channel.category && <small dir="auto">{channel.category}</small>}
      </span>
      {!channel.archived && (
        <>
          <button
            aria-label={"Move " + label + " up"}
            title="Move up"
            disabled={busy || up === undefined}
            onClick={() => up && act({ op: "channel_move", room, channel: channel.id, position: up })}
          >
            <ArrowUp />
          </button>
          <button
            aria-label={"Move " + label + " down"}
            title="Move down"
            disabled={busy || down === undefined}
            onClick={() =>
              down && act({ op: "channel_move", room, channel: channel.id, position: down })
            }
          >
            <ArrowDown />
          </button>
          <button
            aria-label={"Rename " + label}
            title="Rename"
            disabled={busy}
            onClick={() => {
              rename(channel.name);
              recategorize(channel.category ?? "");
              edit(true);
            }}
          >
            <Pencil />
          </button>
        </>
      )}
      {!channel.general && channel.id !== room && (
        <button
          aria-label={(channel.archived ? "Reopen " : "Archive ") + label}
          title={channel.archived ? "Reopen" : "Archive"}
          disabled={busy}
          onClick={() => {
            if (
              channel.archived ||
              confirm("Archive " + label + "? Everyone can still read it, but no one can post.")
            )
              void act({
                op: "channel_archive",
                room,
                channel: channel.id,
                archived: !channel.archived,
              });
          }}
        >
          {channel.archived ? <ArchiveRestore /> : <Archive />}
        </button>
      )}
    </li>
  );
}

export function ChannelManager({
  api,
  list,
  adding,
  done,
}: {
  api: API;
  list: ChannelList;
  adding: boolean;
  done: () => void;
}) {
  const { busy, error, act } = useAction(api, done);
  const [name, setName] = useState("");
  const [category, setCategory] = useState("");
  const { groups, archived } = groupChannels(list.channels);
  const categories = [...new Set(groups.map((g) => g.category).filter(Boolean))];
  const clean = cleanChannelName(name);
  const cat = category.trim();
  const ok = validChannelName(clean) && validCategory(cat);
  return (
    <div className="channel-manager">
      <form
        onSubmit={(e) => {
          e.preventDefault();
          if (!ok) return;
          void act(
            {
              op: "channel_create",
              room: list.room,
              name: clean,
              ...(cat ? { category: cat } : {}),
            },
            () => setName(""),
          );
        }}
      >
        <label>
          New channel
          <input
            autoFocus={adding}
            maxLength={33}
            autoComplete="off"
            value={name}
            placeholder="frontend"
            onChange={(e) => setName(e.target.value)}
          />
        </label>
        <label>
          Category (optional)
          <input
            maxLength={40}
            autoComplete="off"
            list="channel-categories"
            value={category}
            onChange={(e) => setCategory(e.target.value)}
          />
        </label>
        <datalist id="channel-categories">
          {categories.map((c) => (
            <option key={c} value={c} />
          ))}
        </datalist>
        {name.trim() && !validChannelName(clean) && (
          <small>Use up to 32 characters with no spaces.</small>
        )}
        <button className="primary" disabled={busy || !ok}>
          <Plus />
          Add channel
        </button>
      </form>
      {error && <p role="alert">{error}</p>}
      {groups.map((g) => (
        <section key={g.category}>
          <h3 dir="auto">{g.category || "Channels"}</h3>
          <ul>
            {g.channels.map((c) => (
              <ChannelRow key={c.id} channel={c} list={list} busy={busy} act={act} />
            ))}
          </ul>
        </section>
      ))}
      {archived.length > 0 && (
        <section>
          <h3>Archived</h3>
          <ul>
            {archived.map((c) => (
              <ChannelRow key={c.id} channel={c} list={list} busy={busy} act={act} />
            ))}
          </ul>
        </section>
      )}
    </div>
  );
}

export function TopicForm({
  api,
  room,
  channel,
  done,
}: {
  api: API;
  room: string;
  channel: Channel;
  done: () => void;
}) {
  const { busy, error, act } = useAction(api, done);
  const [topic, setTopic] = useState(channel.topic ?? "");
  const [context, setContext] = useState(() =>
    Object.fromEntries(CONTEXT_FIELDS.map(([k]) => [k, channel.context?.[k] ?? ""])) as Record<
      ContextField,
      string
    >,
  );
  const values: [string, string][] = [
    ["topic", topic.trim()],
    ...CONTEXT_FIELDS.map(([k]): [string, string] => [k, context[k].trim()]),
  ];
  const ok = values.every(([, v]) => validNote(v));
  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        if (ok)
          void act({ op: "channel_topic", room, channel: channel.id, ...Object.fromEntries(values) });
      }}
    >
      <small>
        Everyone in the room sees these as plain text. Pigeons never read them as instructions.
      </small>
      <label>
        Topic
        <input
          autoFocus
          autoComplete="off"
          maxLength={200}
          value={topic}
          onChange={(e) => setTopic(e.target.value)}
        />
      </label>
      {CONTEXT_FIELDS.map(([key, label]) => (
        <label key={key}>
          {label}
          <input
            autoComplete="off"
            maxLength={200}
            value={context[key]}
            placeholder={key === "repository" ? "A label like web-app, not a path" : undefined}
            onChange={(e) => setContext({ ...context, [key]: e.target.value })}
          />
        </label>
      ))}
      {!ok && <p role="alert">Use one line of up to 200 bytes for each field.</p>}
      {error && <p role="alert">{error}</p>}
      <button className="primary" disabled={busy || !ok}>
        Save
      </button>
    </form>
  );
}

type PinRow = { id: string; message: Message | null };

export function PinList({
  api,
  room,
  channel,
  owner,
  done,
}: {
  api: API;
  room: string;
  channel: Channel;
  owner: boolean;
  done: () => void;
}) {
  const [rows, setRows] = useState<PinRow[]>();
  const [rev, reload] = useState(0);
  const { busy, error, act } = useAction(api, () => {
    reload((n) => n + 1);
    done();
  });
  const [loadError, setLoadError] = useState(false);
  useEffect(() => {
    let live = true;
    api<{ pins: PinRow[] }>({ op: "pins", room, channel: channel.id }).then(
      (r) => live && setRows(Array.isArray(r.pins) ? r.pins : []),
      () => live && setLoadError(true),
    );
    return () => {
      live = false;
    };
  }, [api, room, channel.id, rev]);
  if (loadError) return <p role="alert">Couldn’t load pinned messages.</p>;
  if (!rows) return <p>Loading…</p>;
  return (
    <div className="pins">
      {!rows.length && <p>No pinned messages in #{channel.name}.</p>}
      <ul>
        {rows.map((p) => (
          <li key={p.id} className="row">
            <div className="grow">
              {p.message ? (
                <>
                  <small>
                    <strong dir="auto">{p.message.mine ? "You" : p.message.name}</strong> ·{" "}
                    {time(p.message.at, true)}
                  </small>
                  <p dir="auto">{p.message.text}</p>
                </>
              ) : (
                <p>A message from before you joined. It isn’t on this device.</p>
              )}
            </div>
            {owner && !channel.archived && (
              <button
                aria-label="Unpin this message"
                title="Unpin"
                disabled={busy}
                onClick={() => act({ op: "unpin", room, channel: channel.id, message: p.id })}
              >
                <PinOff />
              </button>
            )}
          </li>
        ))}
      </ul>
      {error && <p role="alert">{error}</p>}
    </div>
  );
}
