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
  const [height, setHeight] = useState(280);
  const drag = useRef<{ y: number; height: number } | null>(null);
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
        cursorBlink: true,
        fontFamily: "ui-monospace, SFMono-Regular, monospace",
        fontSize: 14,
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
        if (host.current?.clientWidth && host.current.clientHeight) {
          fit.fit();
        }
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

  useEffect(() => {
    const frame = requestAnimationFrame(() => void start());
    return () => {
      cancelAnimationFrame(frame);
      session.current?.dispose();
    };
  }, []);
  useEffect(() => {
    if (!hidden && active) host.current?.querySelector("textarea")?.focus();
  }, [hidden, active]);
  return (
    <section
      className="terminal-panel"
      style={{ flexBasis: `${height}px` }}
      hidden={hidden}
      aria-label="Local terminal"
    >
      <div
        className="terminal-resize"
        role="separator"
        aria-label="Resize terminal panel"
        aria-orientation="horizontal"
        aria-valuemin={160}
        aria-valuemax={Math.max(height, Math.floor(window.innerHeight * 0.7))}
        aria-valuenow={height}
        tabIndex={0}
        onPointerDown={(event) => {
          drag.current = { y: event.clientY, height };
          event.currentTarget.setPointerCapture(event.pointerId);
        }}
        onPointerMove={(event) => {
          if (!drag.current) return;
          setHeight(
            Math.max(
              160,
              Math.min(
                window.innerHeight * 0.7,
                drag.current.height + drag.current.y - event.clientY,
              ),
            ),
          );
        }}
        onPointerUp={() => {
          drag.current = null;
        }}
        onPointerCancel={() => {
          drag.current = null;
        }}
        onKeyDown={(event) => {
          if (event.key === "ArrowUp" || event.key === "ArrowDown") {
            event.preventDefault();
            setHeight((value) =>
              Math.max(
                160,
                Math.min(
                  window.innerHeight * 0.7,
                  value + (event.key === "ArrowUp" ? 24 : -24),
                ),
              ),
            );
          }
        }}
      />
      <div className="terminal-header">
        <span>Terminal · This device</span>
        <button
          onClick={() => {
            session.current?.dispose();
            session.current = undefined;
            setActive(false);
            onClose();
          }}
        >
          Close
        </button>
      </div>
      <div className="terminal-host" ref={host} />
      {!active && error && (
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
