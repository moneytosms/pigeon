import { useRef, type KeyboardEvent, type ReactNode } from "react";
import "./page.css";

type PageProps = {
  title: string;
  icon?: ReactNode;
  views?: string[];
  view?: string;
  pick?: (view: string) => void;
  actions?: ReactNode;
  children: ReactNode;
  narrow?: boolean;
};

export function Page({
  title,
  icon,
  views,
  view,
  pick,
  actions,
  children,
  narrow = false,
}: PageProps) {
  const tabs = useRef<HTMLButtonElement[]>([]);

  function keydown(event: KeyboardEvent<HTMLButtonElement>, index: number) {
    if (!views || (event.key !== "ArrowLeft" && event.key !== "ArrowRight"))
      return;
    event.preventDefault();
    const direction = event.key === "ArrowRight" ? 1 : -1;
    const next = (index + direction + views.length) % views.length;
    tabs.current[next]?.focus();
  }

  return (
    <section className={`page${narrow ? " page-narrow" : ""}`}>
      <div className="page-heading">
        <header className="page-header">
          <div className="page-title">
            {icon}
            <h1>{title}</h1>
          </div>
          {actions}
        </header>
        {views && (
          <div
            className="page-views"
            role="tablist"
            aria-label={`${title} views`}
          >
            {views.map((name, index) => (
              <button
                key={name}
                ref={(node) => {
                  if (node) tabs.current[index] = node;
                }}
                role="tab"
                aria-selected={view === name}
                tabIndex={view === name ? 0 : -1}
                onKeyDown={(event) => keydown(event, index)}
                onClick={() => pick?.(name)}
              >
                {name}
              </button>
            ))}
          </div>
        )}
      </div>
      <div className="page-body">{children}</div>
    </section>
  );
}

export function PageEmpty({
  icon,
  children,
  action,
}: {
  icon?: ReactNode;
  children: ReactNode;
  action?: ReactNode;
}) {
  return (
    <div className="page-empty">
      {icon}
      <p>{children}</p>
      {action}
    </div>
  );
}
