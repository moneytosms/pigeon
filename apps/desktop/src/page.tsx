import type { ReactNode } from "react";
import "./page.css";
import { ViewTabs } from "./ui/components.tsx";

type PageProps = {
  title: string;
  icon?: ReactNode;
  views?: (string | { value: string; label: string; icon?: ReactNode })[];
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
          <div className="page-views">
            <ViewTabs
              label={`${title} views`}
              views={views}
              value={view}
              onChange={pick}
            />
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
