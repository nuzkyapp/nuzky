import type { AgentId } from "../../lib/agent";
import type { AgentKind } from "../../lib/types";
import { CLAY } from "../../lib/agentCursor";
import { BrandIcon, brandColor } from "../BrandIcons";
import { ChatGptLogo } from "../ChatGptLogo";

export const KIND_AGENT: Record<AgentKind, AgentId> = { claudeCode: "claude", codex: "codex", antigravity: "antigravity" };

export function AgentMark({ agent, size = 18 }: { agent: AgentId; size?: 18 | 20 }) {
  const radius = 5;
  const glyph = size === 20 ? 13 : 12;
  if (agent === "claude")
    return (
      <span aria-hidden className="flex shrink-0 items-center justify-center" style={{ width: size, height: size, borderRadius: radius, background: CLAY }}>
        <BrandIcon brand="claude" size={glyph} className="text-white" />
      </span>
    );
  return (
    <span aria-hidden className="flex shrink-0 items-center justify-center bg-white/[.1]" style={{ width: size, height: size, borderRadius: radius }}>
      {agent === "codex" || agent === "chatgpt" ? (
        <ChatGptLogo size={glyph} className="text-fg" />
      ) : agent === "antigravity" ? (
        <BrandIcon brand="gemini" size={glyph} color={brandColor("gemini")} />
      ) : (
        <BrandIcon brand="opencode" size={glyph} className="text-fg" />
      )}
    </span>
  );
}
