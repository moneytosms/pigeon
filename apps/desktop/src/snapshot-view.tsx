import { useEffect, useRef, useState } from "react";
import { Search, Clock3, X } from "lucide-react";
import type { Snapshot } from "./snapshot.ts";
import { Carrier } from "./carrier.tsx";
import "./snapshot.css";

export function SnapshotView({ data }: { data: Snapshot | null }) {
  const search = useRef<HTMLInputElement>(null);
  const [term, setTerm] = useState("");
  const [closed, setClosed] = useState(!data);
  useEffect(() => {
    if (!data || closed) return;
    const check = () => {
      if (Date.now() >= data.expires * 1000) setClosed(true);
    };
    const keys = (event: KeyboardEvent) => {
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "f") {
        event.preventDefault();
        search.current?.select();
      }
    };
    const timer = setInterval(check, 500);
    document.addEventListener("visibilitychange", check);
    window.addEventListener("keydown", keys);
    return () => {
      clearInterval(timer);
      document.removeEventListener("visibilitychange", check);
      window.removeEventListener("keydown", keys);
    };
  }, [data, closed]);

  if (!data || closed || Date.now() >= data.expires * 1000)
    return (
      <div className="app snapshot">
        <p role="status">This snapshot is unavailable or has expired.</p>
      </div>
    );

  const needle = term.trim().toLowerCase();
  const rows = data.messages
    .map((body, index) => ({ body, index }))
    .filter(({ body }) => body.toLowerCase().includes(needle));
  return (
    <div className="app snapshot">
      <main>
        <header>
          <Carrier labelled />
          <h1>#{data.channel}</h1>
          <span>Read-only snapshot</span>
        </header>
        <div className="snapshot-tools">
          <label>
            <Search aria-hidden />
            <input
              ref={search}
              type="search"
              aria-label="Find in snapshot"
              placeholder="Find in snapshot"
              maxLength={128}
              value={term}
              onChange={(event) => setTerm(event.target.value)}
              onKeyDown={(event) => {
                if (event.key === "Escape") setTerm("");
              }}
            />
          </label>
          {term && (
            <button aria-label="Clear search" onClick={() => {
              setTerm("");
              search.current?.focus();
            }}>
              <X />
            </button>
          )}
          <small role="status">{rows.length} of {data.messages.length} shown</small>
        </div>
        <section aria-label="Recent local messages" tabIndex={0}>
          {rows.map(({ body, index }) => (
            <article key={index}>
              <small>{index + 1}</small>
              <p dir="auto">{body}</p>
            </article>
          ))}
          {!rows.length && (
            <p>{needle ? "No matching messages." : "No messages in this channel."}</p>
          )}
        </section>
        <footer>
          <Clock3 aria-hidden />
          <small>Local copy · Source unverified · No live updates</small>
          <small>Expires {new Date(data.expires * 1000).toLocaleTimeString()}</small>
        </footer>
      </main>
    </div>
  );
}
