// Shared owner controls: Segmented, ViewTabs, Select, Menu, Button, IconButton,
// TextInput/TextArea, Checkbox, Toggle, EmptyState, Spinner, Skeleton, Loading, Keycap.
// Tables use the .ui-table classes from ui.css.
import {
  useEffect,
  useRef,
  useState,
  useId,
  type ReactNode,
  type KeyboardEvent,
} from "react";
import { createPortal } from "react-dom";
import { Check, ChevronDown } from "lucide-react";
import "./ui.css";
import { placePopover, typeaheadIndex } from "./behavior.ts";

type Choice = { value: string; label: string; icon?: ReactNode };
function move(
  e: KeyboardEvent,
  index: number,
  length: number,
  change: (n: number) => void,
) {
  let n = index;
  if (e.key === "ArrowRight" || e.key === "ArrowDown") n = (index + 1) % length;
  else if (e.key === "ArrowLeft" || e.key === "ArrowUp")
    n = (index + length - 1) % length;
  else if (e.key === "Home") n = 0;
  else if (e.key === "End") n = length - 1;
  else return;
  e.preventDefault();
  change(n);
}
export function Segmented({
  label,
  options,
  value,
  onChange,
  size = "md",
}: {
  label: string;
  options: Choice[];
  value: string;
  onChange: (v: string) => void;
  size?: "sm" | "md";
}) {
  const refs = useRef<HTMLButtonElement[]>([]);
  return (
    <div
      className={`ui-segmented ui-${size}`}
      role="radiogroup"
      aria-label={label}
    >
      {options.map((o, i) => (
        <button
          key={o.value}
          ref={(n) => {
            if (n) refs.current[i] = n;
          }}
          role="radio"
          aria-checked={value === o.value}
          tabIndex={value === o.value ? 0 : -1}
          onClick={() => onChange(o.value)}
          onKeyDown={(e) =>
            move(e, i, options.length, (n) => {
              onChange(options[n].value);
              refs.current[n]?.focus();
            })
          }
        >
          {o.icon}
          {o.label}
        </button>
      ))}
    </div>
  );
}
export function ViewTabs({
  label,
  views,
  value,
  onChange,
}: {
  label: string;
  views: (Choice | string)[];
  value?: string;
  onChange?: (v: string) => void;
}) {
  const opts = views.map((v) =>
      typeof v === "string" ? { value: v, label: v } : v,
    ),
    refs = useRef<HTMLButtonElement[]>([]);
  return (
    <div className="ui-tabs" role="tablist" aria-label={label}>
      {opts.map((o, i) => (
        <button
          key={o.value}
          ref={(n) => {
            if (n) refs.current[i] = n;
          }}
          role="tab"
          aria-selected={value === o.value}
          tabIndex={value === o.value ? 0 : -1}
          onClick={() => onChange?.(o.value)}
          onKeyDown={(e) =>
            move(e, i, opts.length, (n) => {
              onChange?.(opts[n].value);
              refs.current[n]?.focus();
            })
          }
        >
          {o.icon}
          {o.label}
        </button>
      ))}
    </div>
  );
}
type SelectOption = {
  value: string;
  label: string;
  icon?: ReactNode;
  hint?: string;
  disabled?: boolean;
};
/** Where a popover mounts: inside an open modal dialog, so it shares the
 * dialog's top layer and gets pointer events, else inside the themed app
 * root, so the theme variables apply. */
export function popoverHost(from: Element | null): Element {
  return (
    from?.closest("dialog[open]") ??
    from?.closest(".workspace, .app") ??
    document.body
  );
}
export function Select({
  label,
  value,
  options,
  onChange,
  placeholder,
  size = "md",
  width = "auto",
  disabled = false,
}: {
  label: string;
  value: string;
  options: SelectOption[];
  onChange: (v: string) => void;
  placeholder?: string;
  size?: "sm" | "md";
  width?: "auto" | "full";
  disabled?: boolean;
}) {
  const [open, setOpen] = useState(false),
    [active, setActive] = useState(0),
    [pos, setPos] = useState({ top: 0, left: 0, width: 0 });
  const id = useId();
  const trigger = useRef<HTMLButtonElement>(null),
    list = useRef<HTMLDivElement>(null);
  const selected = options.find((o) => o.value === value);
  function show() {
    if (!trigger.current) return;
    const r = trigger.current.getBoundingClientRect();
    const p = placePopover(
      {
        left: r.left,
        right: r.right,
        top: r.top,
        bottom: r.bottom,
        width: r.width,
      },
      { width: innerWidth, height: innerHeight },
      {
        width: Math.max(r.width, 240),
        height: Math.min(options.length * 36, 320),
      },
    );
    setPos({ top: p.top, left: p.left, width: p.width });
    setActive(
      Math.max(
        0,
        options.findIndex((o) => o.value === value),
      ),
    );
    setOpen(true);
  }
  useEffect(() => {
    if (!open) return;
    list.current?.focus();
    const close = (e: PointerEvent) => {
      if (
        !trigger.current?.contains(e.target as Node) &&
        !list.current?.contains(e.target as Node)
      )
        setOpen(false);
    };
    document.addEventListener("pointerdown", close);
    const reposition = () => {
      if (trigger.current) {
        const r = trigger.current.getBoundingClientRect();
        const p = placePopover(
          {
            left: r.left,
            right: r.right,
            top: r.top,
            bottom: r.bottom,
            width: r.width,
          },
          { width: innerWidth, height: innerHeight },
          {
            width: Math.max(r.width, 240),
            height: Math.min(options.length * 36, 320),
          },
        );
        setPos({ top: p.top, left: p.left, width: p.width });
      }
    };
    window.addEventListener("resize", reposition);
    window.addEventListener("scroll", reposition, true);
    return () => {
      document.removeEventListener("pointerdown", close);
      window.removeEventListener("resize", reposition);
      window.removeEventListener("scroll", reposition, true);
    };
  }, [open, options.length]);
  function key(e: KeyboardEvent<HTMLButtonElement>) {
    if (["Enter", " ", "ArrowDown"].includes(e.key)) {
      e.preventDefault();
      show();
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      show();
      setActive(options.length - 1);
    }
  }
  return (
    <>
      <button
        ref={trigger}
        className={`ui-select ui-${size} ${width === "full" ? "ui-full" : ""}`}
        disabled={disabled}
        aria-label={label}
        aria-haspopup="listbox"
        aria-expanded={open}
        onClick={() => (open ? setOpen(false) : show())}
        onKeyDown={key}
      >
        {selected?.icon}
        {selected?.label ?? placeholder ?? "Select"}
        <ChevronDown size={14} />
      </button>
      {open &&
        createPortal(
          <div
            ref={list}
            className="ui-popover ui-options"
            role="listbox"
            aria-label={label}
            tabIndex={-1}
            aria-activedescendant={`${id}-${active}`}
            style={{
              position: "fixed",
              top: pos.top,
              left: pos.left,
              minWidth: pos.width,
            }}
            onKeyDown={(e) => {
              if (e.key.length === 1 && /\S/.test(e.key)) {
                e.preventDefault();
                setActive(typeaheadIndex(options, e.key, active));
                return;
              }
              if (
                e.key === "ArrowDown" ||
                e.key === "ArrowUp" ||
                e.key === "Home" ||
                e.key === "End"
              ) {
                e.preventDefault();
                let n = active;
                for (let i = 0; i < options.length; i++) {
                  n =
                    e.key === "Home"
                      ? 0
                      : e.key === "End"
                        ? options.length - 1
                        : (n +
                            (e.key === "ArrowDown" ? 1 : -1) +
                            options.length) %
                          options.length;
                  if (!options[n]?.disabled) break;
                }
                setActive(n);
                return;
              }
              if (e.key === "Escape") {
                e.preventDefault();
                e.stopPropagation();
                setOpen(false);
                trigger.current?.focus();
              }
              if (e.key === "Tab") setOpen(false);
              if (e.key === "Enter") {
                // Without this the Enter also clicks the refocused trigger
                // and the list opens again.
                e.preventDefault();
                if (options[active]?.disabled) return;
                onChange(options[active].value);
                setOpen(false);
                trigger.current?.focus();
              }
            }}
          >
            {options.map((o, i) => (
              <button
                role="option"
                id={`${id}-${i}`}
                aria-selected={o.value === value}
                data-active={active === i}
                disabled={o.disabled}
                key={o.value}
                onMouseEnter={() => setActive(i)}
                onClick={() => {
                  onChange(o.value);
                  setOpen(false);
                  trigger.current?.focus();
                }}
              >
                {o.icon}
                {o.label}
                {o.hint && <small>{o.hint}</small>}
                {o.value === value && <Check size={14} aria-hidden="true" />}
              </button>
            ))}
          </div>,
          popoverHost(trigger.current),
        )}
    </>
  );
}
export function Button({
  variant = "secondary",
  size = "md",
  icon,
  children,
  ...props
}: {
  variant?: "primary" | "secondary" | "ghost" | "danger";
  size?: "sm" | "md";
  icon?: ReactNode;
  children?: ReactNode;
} & React.ButtonHTMLAttributes<HTMLButtonElement>) {
  return (
    <button
      {...props}
      className={`ui-btn ui-btn-${variant} ui-${size} ${props.className ?? ""}`}
    >
      {icon}
      {children}
    </button>
  );
}
export function IconButton(
  props: {
    "aria-label": string;
    title?: string;
    icon: ReactNode;
  } & React.ButtonHTMLAttributes<HTMLButtonElement>,
) {
  return (
    <button
      {...props}
      className={`ui-btn ui-btn-ghost ui-icon-btn ${props.className ?? ""}`}
    >
      {props.icon}
    </button>
  );
}
export function Checkbox({
  label,
  ...props
}: { label: string } & React.InputHTMLAttributes<HTMLInputElement>) {
  return (
    <label className="ui-checkbox">
      <input type="checkbox" {...props} />
      <span aria-hidden="true">
        <Check size={12} />
      </span>
      {label}
    </label>
  );
}
export function Toggle({
  label,
  checked,
  onChange,
}: {
  label: string;
  checked: boolean;
  onChange: (v: boolean) => void;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-label={label}
      aria-checked={checked}
      className="ui-toggle"
      onClick={() => onChange(!checked)}
    >
      <span />
    </button>
  );
}
export function TextInput(props: React.InputHTMLAttributes<HTMLInputElement>) {
  return <input {...props} className={`ui-input ${props.className ?? ""}`} />;
}
export function TextArea(
  props: React.TextareaHTMLAttributes<HTMLTextAreaElement>,
) {
  return (
    <textarea {...props} className={`ui-input ${props.className ?? ""}`} />
  );
}
export function EmptyState({
  icon,
  title,
  children,
  action,
}: {
  icon?: ReactNode;
  title: string;
  children: string;
  action?: ReactNode;
}) {
  return (
    <div className="ui-empty">
      {icon}
      <strong>{title}</strong>
      <span>{children}</span>
      {action}
    </div>
  );
}

export function Spinner() {
  return <span className="ui-spinner" aria-hidden="true" />;
}
export function Skeleton({ rows = 3 }: { rows?: number }) {
  return (
    <div className="ui-skeleton">
      {Array.from({ length: rows }, (_, i) => (
        <span key={i} />
      ))}
    </div>
  );
}
export function Loading({
  label,
  children,
}: {
  label: string;
  children?: ReactNode;
}) {
  return (
    <div role="status" aria-live="polite" className="ui-loading">
      <Spinner />
      {children ?? label}
    </div>
  );
}
export function Keycap({ children }: { children: ReactNode }) {
  return <kbd className="ui-keycap">{children}</kbd>;
}
export function Chip({
  children,
  variant,
}: {
  children: ReactNode;
  variant?: "ok" | "warn" | "muted" | "danger";
}) {
  return (
    <span className="ui-chip" data-variant={variant}>
      {children}
    </span>
  );
}
export function Menu({
  trigger,
  items,
}: {
  trigger: ReactNode;
  items: {
    label: string;
    icon?: ReactNode;
    onSelect: () => void;
    danger?: boolean;
    disabled?: boolean;
  }[];
}) {
  const [open, set] = useState(false),
    [active, setActive] = useState(0),
    [pos, setPos] = useState({ top: 0, left: 0, width: 0 });
  const triggerRef = useRef<HTMLButtonElement>(null),
    menuRef = useRef<HTMLDivElement>(null),
    id = useId();
  function show() {
    const r = triggerRef.current?.getBoundingClientRect();
    if (!r) return;
    const p = placePopover(
      {
        left: r.left,
        right: r.right,
        top: r.top,
        bottom: r.bottom,
        width: r.width,
      },
      { width: innerWidth, height: innerHeight },
      { width: 200, height: items.length * 36 + 8 },
    );
    setPos({ top: p.top, left: p.left, width: p.width });
    setActive(
      Math.max(
        0,
        items.findIndex((x) => !x.disabled),
      ),
    );
    set(true);
  }
  useEffect(() => {
    if (!open) return;
    menuRef.current?.focus();
    const reposition = () => {
      const r = triggerRef.current?.getBoundingClientRect();
      if (r) {
        const p = placePopover(
          {
            left: r.left,
            right: r.right,
            top: r.top,
            bottom: r.bottom,
            width: r.width,
          },
          { width: innerWidth, height: innerHeight },
          { width: 200, height: items.length * 36 + 8 },
        );
        setPos({ top: p.top, left: p.left, width: p.width });
      }
    };
    const outside = (e: PointerEvent) => {
      if (
        !menuRef.current?.contains(e.target as Node) &&
        !triggerRef.current?.contains(e.target as Node)
      )
        set(false);
    };
    window.addEventListener("resize", reposition);
    window.addEventListener("scroll", reposition, true);
    document.addEventListener("pointerdown", outside);
    return () => {
      window.removeEventListener("resize", reposition);
      window.removeEventListener("scroll", reposition, true);
      document.removeEventListener("pointerdown", outside);
    };
  }, [open, items.length]);
  function key(e: KeyboardEvent<HTMLDivElement>) {
    if (e.key === "Escape") {
      e.preventDefault();
      set(false);
      triggerRef.current?.focus();
      return;
    }
    if (e.key === "Tab") {
      set(false);
      return;
    }
    if (e.key.length === 1 && /\S/.test(e.key)) {
      e.preventDefault();
      setActive(typeaheadIndex(items, e.key, active));
      return;
    }
    if (["ArrowDown", "ArrowUp", "Home", "End"].includes(e.key)) {
      e.preventDefault();
      let n = active;
      for (let c = 0; c < items.length; c++) {
        n =
          e.key === "Home"
            ? 0
            : e.key === "End"
              ? items.length - 1
              : (n + (e.key === "ArrowDown" ? 1 : -1) + items.length) %
                items.length;
        if (!items[n]?.disabled) break;
      }
      setActive(n);
      return;
    }
    if (e.key === "Enter" || e.key === " ") {
      e.preventDefault();
      const item = items[active];
      if (item && !item.disabled) {
        set(false);
        item.onSelect();
      }
    }
  }
  return (
    <div className="ui-menu">
      <button
        ref={triggerRef}
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={() => (open ? set(false) : show())}
      >
        {trigger}
      </button>
      {open && (
        <div
          ref={menuRef}
          tabIndex={-1}
          onKeyDown={key}
          role="menu"
          className="ui-popover"
          style={{
            position: "fixed",
            top: pos.top,
            left: pos.left,
            minWidth: pos.width,
          }}
        >
          {items.map((i, n) => (
            <button
              role="menuitem"
              id={`${id}-${n}`}
              aria-activedescendant={active === n ? `${id}-${n}` : undefined}
              data-active={active === n}
              onMouseEnter={() => setActive(n)}
              key={n}
              disabled={i.disabled}
              className={i.danger ? "danger" : ""}
              onClick={() => {
                set(false);
                i.onSelect();
              }}
            >
              {i.icon}
              {i.label}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}
