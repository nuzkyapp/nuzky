import { Asterisk, Sparkles } from "lucide-react";
import type { AgentId } from "../../lib/agent";
import { CLAY, GEMINI } from "../../lib/agentCursor";
import { ChatGptLogo } from "../ChatGptLogo";

/** The agent's own mark on a small rounded tile: Claude's asterisk on its clay, the others' logos on a quiet tile. */
export function AgentMark({ agent, size = 18 }: { agent: AgentId; size?: 18 | 20 }) {
  const radius = 5;
  const glyph = size === 20 ? 13 : 12;
  if (agent === "claude")
    return (
      <span aria-hidden className="flex shrink-0 items-center justify-center" style={{ width: size, height: size, borderRadius: radius, background: CLAY }}>
        <Asterisk size={glyph} strokeWidth={2.6} className="text-white" />
      </span>
    );
  return (
    <span aria-hidden className="flex shrink-0 items-center justify-center bg-white/[.1]" style={{ width: size, height: size, borderRadius: radius }}>
      {agent === "codex" || agent === "chatgpt" ? (
        <ChatGptLogo size={glyph} className="text-fg" />
      ) : agent === "antigravity" ? (
        <svg width={glyph} height={glyph} viewBox="0 0 24 24">
          <path fill={GEMINI} d="M12 2c.6 5.4 4.6 9.4 10 10-5.4.6-9.4 4.6-10 10-.6-5.4-4.6-9.4-10-10 5.4-.6 9.4-4.6 10-10z" />
        </svg>
      ) : (
        <Sparkles size={glyph} className="text-fg" />
      )}
    </span>
  );
}
