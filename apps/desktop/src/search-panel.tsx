import { useEffect, useState } from "react";
import { Hash } from "lucide-react";
import {
  excerpt,
  highlight,
  queryTerms,
  MAX_QUERY,
  type Hit,
} from "./search.ts";
import type { API } from "./view-api.ts";
import { Checkbox } from "./ui/components.tsx";

/** Search your notes and room history on this device. Opening a result
 * switches to its room. */
export function SearchPanel({
  api,
  room,
  roomName,
  open,
}: {
  api: API;
  room?: string;
  roomName?: string;
  open: (room: string) => void;
}) {
  const [query, setQuery] = useState("");
  const [here, setHere] = useState(false);
  const [hits, setHits] = useState<Hit[]>();
  const [error, setError] = useState("");
  const terms = queryTerms(query);
  const key = terms ? terms.join(" ") : "";
  useEffect(() => {
    if (!key) {
      setHits(undefined);
      setError("");
      return;
    }
    let live = true;
    const timer = window.setTimeout(async () => {
      try {
        const found = await api<Hit[]>({
          op: "search",
          query: key,
          limit: 20,
          ...(here && room ? { room } : {}),
        });
        if (live) {
          setHits(found);
          setError("");
        }
      } catch {
        if (live)
          setError("Search isn’t available right now. Try again in a moment.");
      }
    }, 250);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [api, key, here, room]);
  return (
    <div className="search-panel">
      <label>
        Search messages
        <input
          type="search"
          autoFocus
          autoComplete="off"
          placeholder="Words to find"
          maxLength={MAX_QUERY}
          value={query}
          onChange={(e) => setQuery(e.target.value)}
        />
      </label>
      {room && (
        <div className="row scope">
          <Checkbox
            label={`Only in #${roomName ?? room}`}
            checked={here}
            onChange={(e) => setHere(e.target.checked)}
          />
        </div>
      )}
      <p className="hint">
        Matches every word, newest first. Search stays on this device.
      </p>
      {query.trim() && !terms && (
        <p role="alert">Use up to 8 words and 200 characters.</p>
      )}
      {error && <p role="alert">{error}</p>}
      {hits && !hits.length && !error && <p>No matches.</p>}
      {hits && hits.length > 0 && (
        <ul className="search-results" aria-label="Search results">
          {hits.map((h) => (
            <li key={h.room + ":" + h.id}>
              <button onClick={() => open(h.room)}>
                <span className="where">
                  <Hash />
                  <span dir="auto">{h.room_name}</span>
                  <span>·</span>
                  <span dir="auto">{h.mine ? "You" : h.name}</span>
                  <time dateTime={new Date(h.at * 1000).toISOString()}>
                    {new Date(h.at * 1000).toLocaleString()}
                  </time>
                </span>
                <span className="text" dir="auto">
                  {highlight(excerpt(h.text, terms ?? []), terms ?? []).map(
                    (s, i) => (s.hit ? <mark key={i}>{s.text}</mark> : s.text),
                  )}
                </span>
              </button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
