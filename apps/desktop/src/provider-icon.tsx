import { Bot } from "lucide-react";
import acp from "./assets/providers/acp.svg?no-inline";
import agy from "./assets/providers/agy.svg?no-inline";
import claude from "./assets/providers/claude.svg?no-inline";
import codex from "./assets/providers/codex.svg?no-inline";
import opencode from "./assets/providers/opencode.svg?no-inline";

const marks: Record<string, string> = { acp, agy, claude, codex, opencode };

const names: Record<string, string> = {
  acp: "ACP agent",
  agy: "Antigravity",
  claude: "Claude Code",
  codex: "Codex",
  opencode: "OpenCode",
};

export function providerName(id: string): string {
  return names[id] ?? id;
}

export function ProviderIcon({ id, size = 18 }: { id: string; size?: number }) {
  const src = marks[id];
  if (!src) return <Bot size={size} aria-hidden="true" />;
  return (
    <img
      src={src}
      alt=""
      aria-hidden="true"
      width={size}
      height={size}
      style={{ objectFit: "contain" }}
    />
  );
}
