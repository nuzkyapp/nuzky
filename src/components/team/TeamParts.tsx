import { useState, type KeyboardEvent, type MouseEvent, type ReactNode } from "react";
import { AlertTriangle, History, Pencil, RotateCw, SquareArrowOutUpRight, Trash2, Undo2, WifiOff } from "lucide-react";
import { api } from "../../lib/api";
import { changeTeam, trashTeamItem } from "../../lib/teamItems";
import { openTeamHome, type TeamTab } from "../../lib/teams";
import type { TeamEntry, TeamItemKind, TeamView } from "../../lib/types";
import { NameField } from "../inspector/CaptionStyles";
import { Button, IconButton, LockReason, Menu, ProgressBar, type MenuEntry } from "../ui";
import { TeamMark } from "./TeamMark";

const TAB: Record<TeamItemKind, TeamTab> = { image: "images", sound: "music", "youtube-song": "music", "caption-style": "style", rule: "style", setting: "style", template: "templates", font: "looks", lut: "looks" };
const TAB_NAMES: Partial<Record<TeamTab, string>> = { images: "images", music: "music", style: "style", looks: "fonts and filters" };

/** The head of a team's section in a panel: its mark, name and how many things it has here, and the way to Team home. */
export function TeamHead({ team, entries, kind, children, className = "" }: { team: TeamView; entries: TeamEntry[]; kind: TeamItemKind; children?: ReactNode; className?: string }) {
  const { name, id } = team.team;
  const coming = entries.filter(({ file }) => file === "coming").length;
  const here = entries.length - coming;
  const tab = TAB[kind];
  return (
    <div className={`flex flex-col gap-2 ${className}`}>
      <div className="flex min-h-6 items-center gap-2">
        <h3 className="flex min-w-0 items-center gap-2 text-[13px] font-semibold text-fg">
          <TeamMark name={name} />
          <span className="truncate" title={name}>
            {name}
          </span>
          <span className="tabular shrink-0 text-[12px] font-normal text-muted">{coming > 0 ? `${here} of ${entries.length} here` : entries.length}</span>
        </h3>
        {/* These change no video, so they stay open while an agent edits. */}
        <LockReason.Provider value={null}>
          <span className="ml-auto flex shrink-0 items-center gap-1">
            {children}
            <IconButton quiet label={`Open ${name}'s ${TAB_NAMES[tab]} in Team home`} className="-mr-1 h-6 w-6" onClick={() => openTeamHome(id, tab)}>
              <SquareArrowOutUpRight size={14} />
            </IconButton>
          </span>
        </LockReason.Provider>
      </div>
      {coming > 0 && team.sync.state !== "offline" && team.sync.state !== "failed" && <ProgressBar value={here / entries.length} label={`Downloading what ${name} shares`} />}
      <TeamNotice team={team} />
    </div>
  );
}

const plural = (n: number, one: string) => `${n} ${one}${n === 1 ? "" : "s"}`;

/** What keeps this computer and the team apart now: no internet, no room, or why syncing failed. */
function TeamNotice({ team: { team, sync } }: { team: TeamView }) {
  const line = (icon: ReactNode, text: string, action?: { label: string; run: () => void }) => (
    <div role="status" data-team-notice={sync.state} className="flex items-start gap-2 text-[12px] leading-4 text-muted">
      <span className="mt-px shrink-0">{icon}</span>
      <span className="min-w-0 flex-1">
        {text}
        {action && " "}
        {action && (
          <button type="button" onClick={action.run} className="font-medium text-accent hover:underline">
            {action.label}
          </button>
        )}
      </span>
    </div>
  );
  const warn = <AlertTriangle size={14} className="text-warn" />;
  if (sync.state === "offline") return line(<WifiOff size={14} />, "You're offline. The team's things work, and what you add goes to the others later.");
  if (sync.state === "storageFull")
    return line(warn, `The team's storage is full, so ${plural(sync.refused.length || sync.waiting || 1, "thing")} you added ${(sync.refused.length || sync.waiting) > 1 ? "aren't" : "isn't"} shared yet.`, { label: "See what takes space", run: () => openTeamHome(team.id, "people") });
  if (sync.state === "blocked" || sync.state === "failed") return line(warn, sync.error ?? "The team's things couldn't be brought up to date.", sync.state === "failed" ? { label: "Try again", run: () => void api.teamsSyncNow() } : undefined);
  return null;
}

/** The head of the person's own things under the team's, folded until they ask for them. */
export function OwnHead({ title, count, shown, onToggle, children }: { title: string; count: number; shown: boolean; onToggle: () => void; children?: ReactNode }) {
  return (
    <div className="flex min-h-6 items-center gap-1.5">
      <h3 className="flex min-w-0 items-baseline gap-1.5 text-[13px] font-semibold text-fg">
        <span className="truncate">{title}</span> <span className="tabular text-[12px] font-normal text-muted">{count}</span>
      </h3>
      <span className="ml-auto flex shrink-0 items-center gap-1">
        {children}
        <LockReason.Provider value={null}>
          <Button variant="ghost" aria-expanded={shown} aria-label={`${shown ? "Hide" : "Show"} ${title.toLowerCase()}`} className="-mr-1 h-6 px-1 text-[12px] text-accent! hover:text-accent!" onClick={onToggle}>
            {shown ? "Hide" : "Show"}
          </Button>
        </LockReason.Provider>
      </span>
    </div>
  );
}

type Opened = { entry: TeamEntry; use: MenuEntry | null; at: { x: number; y: number }; keyboard: boolean; /** Its tile or row, where the keyboard goes back to. */ box: Element | null };

const focusIn = (box: Element | null | undefined) => requestAnimationFrame(() => box?.querySelector<HTMLElement>("button")?.focus({ preventScroll: true }));

/**
 * The menu of a team's things in a panel: using one, Rename (F2), Earlier versions and Move to trash, which change the
 * team's library and no video. `field` is where the new name is typed; `on` gives a tile or a row its keys.
 */
export function useTeamMenu(team: TeamView) {
  const [opened, setOpened] = useState<Opened | null>(null);
  const [naming, setNaming] = useState<{ entry: TeamEntry; box: Element | null } | null>(null);
  const id = team.team.id;
  const named = () => {
    focusIn(naming?.box);
    setNaming(null);
  };
  const on = (entry: TeamEntry, use: MenuEntry | null) => ({
    "data-team-item": entry.item.id,
    onContextMenu: (e: MouseEvent) => {
      e.preventDefault();
      setOpened({ entry, use, at: { x: e.clientX, y: e.clientY }, keyboard: false, box: e.currentTarget });
    },
    onKeyDown: (e: KeyboardEvent<HTMLElement>) => {
      if (e.key === "F2") {
        e.preventDefault();
        setNaming({ entry, box: e.currentTarget });
      } else if (e.key === "ContextMenu" || (e.shiftKey && e.key === "F10")) {
        e.preventDefault();
        const r = (e.target as HTMLElement).getBoundingClientRect();
        setOpened({ entry, use, at: { x: r.left, y: r.bottom + 4 }, keyboard: true, box: e.currentTarget });
      }
    },
  });
  /** Opens it under a button. */
  const under = (entry: TeamEntry, use: MenuEntry | null) => (e: MouseEvent<HTMLElement>) => {
    const r = e.currentTarget.getBoundingClientRect();
    setOpened({ entry, use, at: { x: r.left, y: r.bottom + 4 }, keyboard: e.detail === 0, box: e.currentTarget.closest("[data-team-item]") });
  };
  const items = ({ entry, use, box }: Opened): MenuEntry[] => [
    ...(use ? [use, "separator" as const] : []),
    ...(entry.refused
      ? [
          { label: "Try sharing it again", icon: <RotateCw size={14} />, run: () => void changeTeam(id, (account) => api.teamRetry(account, id)) },
          { label: "Undo my change", icon: <Undo2 size={14} />, run: () => void changeTeam(id, (account) => api.teamDiscardChange(account, id, entry.item.id)) },
          "separator" as const,
        ]
      : []),
    { label: "Rename", icon: <Pencil size={14} />, keys: "F2", run: () => setNaming({ entry, box }) },
    { label: "Earlier versions", icon: <History size={14} />, run: () => openTeamHome(id, TAB[entry.item.kind], entry.item.id) },
    "separator",
    {
      label: "Move to trash",
      icon: <Trash2 size={14} />,
      danger: true,
      run: () => {
        const beside = [box?.nextElementSibling, box?.previousElementSibling].find((el) => el?.matches("[data-team-item]"));
        void trashTeamItem(team, entry).then(() => document.activeElement === document.body && focusIn(beside));
      },
    },
  ];
  return {
    on,
    under,
    field: naming && (
      <LockReason.Provider value={null}>
        <NameField
          key={naming.entry.item.id}
          label={`Name of ${naming.entry.item.name}`}
          initial={naming.entry.item.name}
          maxLength={120}
          onSave={(name) => {
            const { item } = naming.entry;
            named();
            if (name !== item.name) void changeTeam(id, (account) => api.teamRenameItem(account, id, item.id, name));
          }}
          onCancel={named}
        />
      </LockReason.Provider>
    ),
    menu: opened && <Menu label={opened.entry.item.name} at={opened.at} keyboard={opened.keyboard} items={items(opened)} onClose={() => setOpened(null)} />,
  };
}

/** What a thing of the team says of itself while the others do not have it, or this computer does not. */
export function stateOf(entry: TeamEntry, team: TeamView): { text: string; why?: string; warn?: boolean } | null {
  const offline = team.sync.state === "offline";
  if (entry.refused) return { text: "Not shared", why: entry.refused, warn: true };
  if (entry.waiting) return { text: offline ? "Waits for the internet" : "Being shared…" };
  if (entry.file === "coming") return { text: offline ? "Comes once you're online" : team.sync.state === "failed" ? "Not here yet" : "Downloading…" };
  if (entry.file === "unusable") return { text: "Can't be used here", why: "The file is damaged or not what it says it is. Ask who shared it to add it again.", warn: true };
  return null;
}
