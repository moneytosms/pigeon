import { useEffect, useRef, useState } from "react";
import "@xterm/xterm/css/xterm.css";
import "./terminal.css";

export function TerminalPanel({
  hidden,
  onClose,
}: {
  hidden: boolean;
  onClose: () => void;
}) {
  const host = useRef<HTMLDivElement>(null);
  const [error, setError] = useState("");
  const [starting, setStarting] = useState(false);
  const [active, setActive] = useState(false);
  const session = useRef<{ id: string; dispose: () => void } | undefined>(
    undefined,
  );

  async function start() {
    if (starting || session.current) return;
    setStarting(true);
    setError("");
    let cleanup = () => {};
    try {
      const [{ Terminal }, { FitAddon }, { Channel, invoke }] =
        await Promise.all([
          import("@xterm/xterm"),
          import("@xterm/addon-fit"),
          import("@tauri-apps/api/core"),
        ]);
      if (!host.current) return;
      const term = new Terminal({
        convertEol: true,
        fontFamily: "ui-monospace, SFMono-Regular, monospace",
        fontSize: 12,
        theme: { background: "#111" },
      });
      cleanup = () => term.dispose();
      const fit = new FitAddon();
      term.loadAddon(fit);
      term.open(host.current);
      fit.fit();
      const output = new Channel<string>();
      output.onmessage = (data) => term.write(data);
      const id = await invoke<string>("terminal_start", {
        output,
        cols: term.cols,
        rows: term.rows,
      });
      const close = () => {
        term.dispose();
        void invoke("terminal_close", { id }).catch(() => {});
      };
      cleanup = close;
      if (!host.current) return close();
      const input = term.onData(
        (data) => void invoke("terminal_write", { id, data }).catch(() => {}),
      );
      const resize = term.onResize(
        ({ cols, rows }) =>
          void invoke("terminal_resize", { id, cols, rows }).catch(() => {}),
      );
      const observer = new ResizeObserver(() => {
        if (host.current?.clientWidth) fit.fit();
      });
      observer.observe(host.current);
      session.current = {
        id,
        dispose: () => {
          observer.disconnect();
          input.dispose();
          resize.dispose();
          close();
        },
      };
      setActive(true);
      term.focus();
    } catch {
      cleanup();
      setError("Couldn’t start the local terminal.");
    } finally {
      setStarting(false);
    }
  }

  useEffect(() => () => session.current?.dispose(), []);
  return (
    <section
      className="terminal-panel"
      hidden={hidden}
      aria-label="Local terminal"
    >
      <div className="terminal-header">
        <span>Terminal · This device</span>
        <button
          onClick={() => {
            session.current?.dispose();
            session.current = undefined;
            onClose();
          }}
        >
          Close
        </button>
      </div>
      <div className="terminal-host" ref={host} />
      {!active && (
        <div className="terminal-start">
          <button
            disabled={starting}
            onClick={(e) => {
              if (e.isTrusted) void start();
            }}
          >
            {starting ? "Starting…" : "Start terminal"}
          </button>
          {error && <span role="status">{error}</span>}
        </div>
      )}
    </section>
  );
}
