import { Bot } from "lucide-react";
import acp from "./assets/providers/acp.svg?no-inline";
import agy from "./assets/providers/agy.svg?no-inline";
import auggie from "./assets/providers/auggie.svg?no-inline";
import claude from "./assets/providers/claude.svg?no-inline";
import cline from "./assets/providers/cline.svg?no-inline";
import codex from "./assets/providers/codex.svg?no-inline";
import cursor from "./assets/providers/cursor.svg?no-inline";
import dsh from "./assets/providers/dsh.svg?no-inline";
import gemini from "./assets/providers/gemini.svg?no-inline";
import goose from "./assets/providers/goose.svg?no-inline";
import kilo from "./assets/providers/kilo.svg?no-inline";
import kimi from "./assets/providers/kimi.png?no-inline";
import kiro from "./assets/providers/kiro.png?no-inline";
import opencode from "./assets/providers/opencode.svg?no-inline";
import qwen from "./assets/providers/qwen.svg?no-inline";

const marks: Record<string, string> = {
  acp,
  agy,
  antigravity: agy,
  auggie,
  claude,
  cline,
  codex,
  cursor,
  dsh,
  gemini,
  goose,
  kilo,
  kimi,
  kiro,
  opencode,
  qwen,
};

const names: Record<string, string> = {
  acp: "ACP agent",
  agy: "Antigravity",
  antigravity: "Antigravity",
  claude: "Claude Code",
  codex: "Codex",
  opencode: "OpenCode",
  gemini: "Gemini CLI",
  qwen: "Qwen Code",
  goose: "goose",
  kimi: "Kimi CLI",
  kilo: "Kilo Code",
  cline: "Cline",
  auggie: "Auggie (Augment)",
  codebuddy: "CodeBuddy Code",
  copilot: "GitHub Copilot CLI",
  cursor: "Cursor Agent",
  devin: "Devin",
  droid: "Factory Droid",
  hermes: "Hermes Agent",
  kiro: "Kiro CLI",
  mimo: "MiMo Code",
  "qoder-cn": "Qoder CLI (China)",
  dsh: "DeepSeek Harness",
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
