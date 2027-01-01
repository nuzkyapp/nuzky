import { Box, HardDrive, Keyboard, Music2, Puzzle, Settings2, Shield, Sparkles, UserRound, type LucideIcon } from "lucide-react";
import { ACTIONS, keysOf, systemKey } from "./keys";
import { fold } from "./library";
import { PANE_TITLES, type Pane } from "./settings";
import { useUpdates } from "./updates";

export const PANE_ICONS: Record<Pane, LucideIcon> = {
  account: UserRound,
  general: Settings2,
  ai: Sparkles,
  models: Box,
  sounds: Music2,
  plugins: Puzzle,
  keyboard: Keyboard,
  storage: HardDrive,
  privacy: Shield,
};

/** What the palette finds in Settings besides the keys: a setting's name, the pane and row it is on, and other words people use for it. */
const ENTRIES: { label: string; pane: Pane; target: string; words?: string }[] = [
  { label: "Nuzky account", pane: "account", target: "account", words: "sign in sign up log in register create google email password profile sync" },
  { label: "Teams", pane: "account", target: "teams", words: "new team company share invite people logos firma tým" },
  { label: "Check for updates", pane: "general", target: "updates", words: "version update new" },
  { label: "Check for updates automatically", pane: "general", target: "auto-update", words: "daily" },
  { label: "Go back to an earlier version", pane: "general", target: "updates", words: "downgrade previous older" },
  { label: "Get set up", pane: "general", target: "setup", words: "start models download" },
  { label: "Run setup again", pane: "general", target: "welcome", words: "onboarding welcome start keys ai account privacy intro" },
  { label: "Play the intro again", pane: "general", target: "intro", words: "onboarding first cut start learn help" },
  { label: "Keys from another editor", pane: "general", target: "keys-question", words: "ask again capcut premiere final cut davinci resolve shortcuts" },
  { label: "Terminal command", pane: "general", target: "terminal", words: "cli command line shell script nuzky path" },
  { label: "ChatGPT account", pane: "ai", target: "chatgpt", words: "openai sign in out plan usage" },
  { label: "ElevenLabs account", pane: "ai", target: "elevenlabs", words: "api key sounds music voices transcript captions credits connect disconnect" },
  { label: "Agent access", pane: "ai", target: "agent-access", words: "mcp agents outside edit" },
  { label: "Connect Claude Code, Codex or Gemini", pane: "ai", target: "agents", words: "agent cursor opencode claude desktop mcp setup copy" },
  { label: "Learn from my edits", pane: "ai", target: "learn", words: "your style export" },
  { label: "Spoken language", pane: "models", target: "speech", words: "captions transcript whisper language" },
  { label: "Captions model", pane: "models", target: "speech", words: "fast balanced most accurate whisper elevenlabs online transcript remove delete" },
  { label: "Names", pane: "models", target: "names", words: "glossary vocabulary spelling words brands tools transcript captions recognition" },
  { label: "Face and person models", pane: "models", target: "vision", words: "faces people cover blur reframe" },
  { label: "Voices", pane: "models", target: "voices", words: "read aloud voiceover speech text czech klara marek remove delete" },
  { label: "Freesound key", pane: "sounds", target: "freesound", words: "api key sound effects search" },
  { label: "yt-dlp", pane: "sounds", target: "ytdlp", words: "youtube music download link" },
  { label: "Run plugins automatically", pane: "plugins", target: "plugins-auto", words: "after import before export" },
  { label: "Plugins with full access", pane: "plugins", target: "plugins-access", words: "revoke allow files internet" },
  { label: "Keys like another editor", pane: "keyboard", target: "keys-preset", words: "capcut premiere final cut davinci resolve shortcuts" },
  { label: "Import keys from a file", pane: "keyboard", target: "keys-preset", words: "kys commandset shortcuts" },
  { label: "Storage", pane: "storage", target: "storage", words: "disk space cache clear free size" },
  { label: "Privacy", pane: "privacy", target: "privacy", words: "network internet online data" },
];

export type SettingFound = { label: string; pane: Pane; target: string; keys?: string[] };

/** Settings whose name, pane or words hold every typed word, then the editor's keys by action or key, each with the pane and row it is on. */
export function findSettings(query: string, updates = useUpdates.getState().enabled): SettingFound[] {
  const words = fold(query).split(/\s+/).filter(Boolean);
  if (!words.length) return [];
  const hit = (text: string) => words.every((w) => fold(text).includes(w));
  // A copy that doesn't update itself has no update settings to find.
  const settings = ENTRIES.filter((e) => (updates || (e.target !== "updates" && e.target !== "auto-update")) && hit(`${e.label} ${PANE_TITLES[e.pane]} ${e.words ?? ""}`));
  const keys = ACTIONS.filter((a) => hit(`${a.label} ${keysOf(a.id).flatMap((k) => [k, systemKey(k)]).join(" ")} shortcut key`)).map((a) => ({
    label: a.label,
    pane: "keyboard" as const,
    target: `key:${a.id}`,
    keys: keysOf(a.id),
  }));
  return [...settings, ...keys];
}
