import { useLayoutEffect, useRef, useState } from "react";
import { Hash, AtSign, Search, SendHorizontal, ArrowRight, X } from "lucide-react";
import { Carrier } from "./carrier.tsx";
import "./demo-guide.css";

// Illustrations are fixed examples. Never read or modify chat, drafts or snapshots.
export function DemoGuide({
  close,
  sendOnEnter,
}: {
  close: () => void;
  sendOnEnter: boolean;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const next = useRef<HTMLButtonElement>(null);
  const [index, setIndex] = useState(0);
  const steps = [
    {
      title: "Welcome to Pigeon",
      icon: Hash,
      sample: "BeachHack / #backend",
      text: "Try #backend in BeachHack. Press Ctrl or ⌘ + K and type backend to find it.",
    },
    {
      title: "Write a local message",
      icon: SendHorizontal,
      sample: "Ready to test the sign-in form?",
      text: `Type in the message box. ${sendOnEnter ? "Enter sends" : "Ctrl or ⌘ + Enter sends"} and Shift + Enter adds a line. Each channel keeps its own draft until reload.`,
    },
    {
      title: "Mention a teammate",
      icon: AtSign,
      sample: <><span>@Arjun</span> Is the API ready?</>,
      text: "In BeachHack, type @Ar, then press Enter to select Arjun. Pasting a name only adds text. Nobody gets notified in this demo.",
    },
    {
      title: "Jump back to a message",
      icon: Search,
      sample: "API contract",
      text: "In BeachHack’s #backend, press Ctrl or ⌘ + F and search for API contract. Press Enter to jump to the first match. Search covers the current channel only.",
    },
  ];
  const step = steps[index];
  const last = index === steps.length - 1;

  useLayoutEffect(() => {
    const el = dialog.current!;
    el.showModal();
    next.current?.focus({ preventScroll: true });
    return () => {
      el.close();
      // Settings unmounts when it hands off to this dialog.
      queueMicrotask(() => {
        if (document.activeElement === document.body) {
          document.getElementById("demo-help")?.focus();
        }
      });
    };
  }, []);

  function go(value: number) {
    if (value < 0 || value >= steps.length) return;
    setIndex(value);
    if (value === 0) next.current?.focus({ preventScroll: true });
    dialog.current!.querySelector(".guide-step")!.scrollTop = 0;
  }
  return (
    <dialog
      ref={dialog}
      className="demo-guide"
      aria-labelledby="guide-title"
      aria-describedby="guide-scope"
      onCancel={(e) => {
        e.preventDefault();
        close();
      }}
      onKeyDown={(e) => {
        if (e.altKey || e.ctrlKey || e.metaKey || e.shiftKey || e.nativeEvent.isComposing) return;
        if (e.key === "ArrowLeft" || e.key === "ArrowRight") {
          e.preventDefault();
          go(index + (e.key === "ArrowRight" ? 1 : -1));
        }
      }}
    >
      <header>
        <h2 id="guide-title"><Carrier />Demo guide</h2>
        <button aria-label="Close guide" onClick={close}><X aria-hidden /></button>
      </header>
      <small id="guide-scope">No peers or agents. Reload to reset.</small>
      <div className="guide-step" tabIndex={0} role="region" aria-label="Tour step" aria-live="polite" aria-atomic="true">
        <small>Step {index + 1} of {steps.length}</small>
        <h3>{step.title}</h3>
        <div className="guide-example" aria-hidden="true">
          <step.icon /> <div>{step.sample}</div>
        </div>
        <p>{step.text}</p>
        {index === 0 && (
          <dl className="guide-modes">
            <dt>Live chat</dt>
            <dd>Pair two terminals on one computer. See the repo’s <code>docs/human-chat.md</code>.</dd>
            <dt>Desktop</dt>
            <dd>Only the native app can pair two windows or open a read-only snapshot from the CLI. This demo cannot.</dd>
          </dl>
        )}
      </div>
      <div className="guide-actions">
        <button onClick={close}>Skip</button>
        <button disabled={index === 0} onClick={() => go(index - 1)}>Back</button>
        <button className="primary" ref={next} onClick={() => last ? close() : go(index + 1)}>
          {last ? "Done" : "Next"} <ArrowRight aria-hidden />
        </button>
      </div>
    </dialog>
  );
}
