import { useState, type ReactElement, type ReactNode } from "react";
import ReactMarkdown, { type Components } from "react-markdown";
import remarkGfm from "remark-gfm";
import { safeMarkdownUrl } from "./chat-markdown-url.mjs";
import "./chat-markdown.css";

const components: Components = {
  img: ({ alt }) => <span>{alt}</span>,
  a: ({ href, children }) =>
    !href || (typeof children === "string" && children.endsWith(">")) ? (
      <>{children}</>
    ) : (
      <a href={safeMarkdownUrl(href)} target="_blank" rel="noreferrer">
        {children}
      </a>
    ),
  code: ({ children, className }) => (
    <code className={className}>{children}</code>
  ),
  pre: ({ children }) => <CodeBlock>{children}</CodeBlock>,
};

function CodeBlock({ children }: { children: ReactNode }) {
  const [copyLabel, setCopyLabel] = useState("Copy");
  const code = extractCode(children);
  const language = (
    children as ReactElement<{ className?: string }>
  )?.props?.className?.replace(/^language-/, "");
  async function copy() {
    try {
      await navigator.clipboard.writeText(code);
      setCopyLabel("Copied");
      window.setTimeout(() => setCopyLabel("Copy"), 1600);
    } catch {
      setCopyLabel("Copy failed");
    }
  }

  return (
    <div className="chat-code-block">
      <div className="chat-code-toolbar">
        <span>{language || "Code"}</span>
        <button
          type="button"
          className="chat-code-copy"
          onClick={() => void copy()}
        >
          {copyLabel}
        </button>
      </div>
      <pre>{children}</pre>
    </div>
  );
}

function extractCode(children: ReactNode): string {
  if (typeof children === "string") return children;
  if (Array.isArray(children)) return children.map(extractCode).join("");
  if (children && typeof children === "object" && "props" in children) {
    return extractCode(
      (children as ReactElement<{ children?: ReactNode }>).props.children,
    );
  }
  return "";
}

export function ChatMarkdown({ text }: { text: string }) {
  return (
    <div className="chat-markdown" dir="auto">
      <ReactMarkdown
        remarkPlugins={[remarkGfm]}
        components={components}
        urlTransform={safeMarkdownUrl}
      >
        {text}
      </ReactMarkdown>
    </div>
  );
}
