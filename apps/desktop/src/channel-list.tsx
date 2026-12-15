// Sidebar channel list and the channel bar under the room header. Names,
// categories, topics and context come from the room host: plain text only.
import { Archive, Hash, Pencil, Pin, Plus, Settings2 } from "lucide-react";
import {
  contextRows,
  groupChannels,
  type Channel,
  type ChannelList as List,
} from "./channels.ts";

export function ChannelList({
  list,
  current,
  owner,
  pick,
  manage,
}: {
  list: List;
  current?: Channel;
  owner: boolean;
  pick: (id: string) => void;
  manage: (add: boolean) => void;
}) {
  const { groups, archived } = groupChannels(list.channels);
  const item = (c: Channel) => (
    <button
      key={c.id}
      onClick={() => pick(c.id)}
      aria-current={current?.id === c.id}
      aria-label={"#" + c.name + (c.archived ? ", archived" : "")}
    >
      {c.archived ? <Archive /> : <Hash />}
      <span dir="auto">{c.name}</span>
    </button>
  );
  return (
    <>
      <div className="row spread">
        <h3>Channels</h3>
        {owner && (
          <span className="row channel-actions">
            <button
              aria-label="Add a channel"
              title="Add a channel"
              onClick={() => manage(true)}
            >
              <Plus />
            </button>
            <button
              aria-label="Manage channels"
              title="Manage channels"
              onClick={() => manage(false)}
            >
              <Settings2 />
            </button>
          </span>
        )}
      </div>
      <nav aria-label="Channels" className="channels">
        {groups.map((g) =>
          g.category ? (
            <div role="group" aria-label={g.category} key={g.category}>
              <h4 aria-hidden="true" dir="auto">
                {g.category}
              </h4>
              {g.channels.map(item)}
            </div>
          ) : (
            <div key="">{g.channels.map(item)}</div>
          ),
        )}
        {archived.length > 0 && (
          <div role="group" aria-label="Archived">
            <h4 aria-hidden="true">Archived</h4>
            {archived.map(item)}
          </div>
        )}
      </nav>
    </>
  );
}

export function ChannelHeader({
  channel,
  owner,
  topics,
  showPins,
  editTopic,
}: {
  channel: Channel;
  owner: boolean;
  topics: boolean;
  showPins: () => void;
  editTopic: () => void;
}) {
  const details = topics ? contextRows(channel.context) : [];
  const pins = channel.pins?.length ?? 0;
  return (
    <section className="channel-bar" aria-label={"Channel #" + channel.name}>
      <div className="row">
        <Hash aria-hidden="true" />
        <strong dir="auto">{channel.name}</strong>
        {channel.archived && <span className="tag">Archived · read only</span>}
        {topics && (
          <span className="row channel-actions">
            <button
              onClick={showPins}
              aria-label={"Pinned messages, " + pins}
              title="Pinned messages"
            >
              <Pin />
              {pins > 0 && pins}
            </button>
            {owner && !channel.archived && (
              <button
                onClick={editTopic}
                aria-label="Edit topic and context"
                title="Edit topic and context"
              >
                <Pencil />
              </button>
            )}
          </span>
        )}
      </div>
      {topics && channel.topic && (
        <p className="topic" dir="auto">
          {channel.topic}
        </p>
      )}
      {details.length > 0 && (
        <dl className="context">
          {details.map((d) => (
            <div key={d.key}>
              <dt>{d.label}</dt>
              <dd dir="auto">{d.value}</dd>
            </div>
          ))}
        </dl>
      )}
    </section>
  );
}
