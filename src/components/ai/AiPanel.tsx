import { openTimeline } from "../../lib/timelines";
import { Fragment, createContext, useContext, useEffect, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import {
  AudioWaveform,
  AlertCircle,
  AlertTriangle,
  ArrowDown,
  ArrowLeft,
  ArrowUp,
  Captions,
  Check,
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  CircleStop,
  Clapperboard,
  Copy,
  Download,
  ExternalLink,
  Film,
  GripVertical,
  Image as ImageIcon,
  Info,
  Loader2,
  LocateFixed,
  Plug,
  MessagesSquare,
  MessageSquareText,
  Plus,
  Minus,
  RefreshCw,
  RotateCw,
  ScanEye,
  ScanFace,
  Scissors,
  Brush, Contrast, Sparkles,
  Speech,
  Square,
  SquarePen,
  Undo2,
  X,
  LayoutTemplate,
} from "lucide-react";
import { pickFiles } from "../../lib/pick";
import {
  agentName,
  missingAgent,
  attach,
  detach,
  choose,
  chooseAgent,
  clipName,
  contextParts,
  seesPictures,
  jobText,
  loadAgents,
  loadChats,
  makeThumbnail,
  newChat,
  openChat,
  send,
  sendBlocked,
  steer,
  steerBlocked,
  stop,
  useAgent,
  type AgentErrorCode,
  type AgentId,
  type AiAbout,
  type Attachment,
  type ChatItem,
  type CliAgentId,
  type RunChange,
  type Step,
} from "../../lib/agent";
import { useSandbox } from "../../lib/system";
import { Command } from "../setup/agentConnect";
import { grouped, replies, rowDetail, type AiTask } from "../../lib/agentSteps";
import { openTemplate, stopUsing } from "../../lib/template";
import { FILL_WITH_AI } from "../../lib/templates";
import { emptyShots } from "../../lib/shots";
import { DOCK_LABELS, TOO_NARROW, useDock, useDockLayout, type Column, type DockMode } from "../../lib/dock";
import { api, type WebPage } from "../../lib/api";
import { copyText } from "../../lib/clipboard";
import { FINISH_DRAFT } from "../../lib/capcut";
import { downloadModels, useCover } from "../../lib/cover";
import { chose } from "../../lib/exit";
import { openSettings } from "../../lib/settings";
import { openRecap, undoRun, useLockWhy, useEditor } from "../../lib/store";
import { useIntroRuns, useMove } from "../../lib/intro";
import { formatDuration, formatTime, whenLabel } from "../../lib/time";
import { Button, ElapsedSince, IconButton, LockReason, ProgressBar, SegThumb, Segmented, lockedProps, tabListKeys } from "../ui";
import { answerModelQuestion, questionTitle } from "../ModelQuestionDialog";
import { AgentMark } from "./AgentMark";
import { formatBytes } from "../settings/parts";
import { VoiceDetails } from "../VoiceTerms";
import { LooksCard, MemberView, SharedPart, TeamDone, TeamMenu, TeamTabs } from "./Team";
import { Markdown } from "./Markdown";
import { IMAGE_EXTENSIONS, VIDEO_EXTENSIONS } from "../panel/assets";
import { ChatGptLogo } from "../ChatGptLogo";
import { ContinueButton } from "../settings/ChatGptSection";
import { openWebPage } from "../WebPage";
import { continueWithChatGpt, openChatGpt, planReady, useChatGpt } from "../../lib/chatgpt";
import { EFFORTS, chooseEffort, chooseModel, effortLabel, loadModels, ownDefault, ownDefaultLabel, resolved, useModels } from "../../lib/models";
import type { AgentModel } from "../../lib/types";
import { moveFloatBy, startMove } from "./AiDock";
import { useKeyLabels } from "../../lib/keys";
import { questionNeed } from "../../lib/modelQuestion";

const INSTALL: Record<CliAgentId, WebPage> = { claude: "claudeCodeSetup", codex: "codexSetup", opencode: "openCodeSetup", antigravity: "antigravitySetup" };
const COMMAND: Record<CliAgentId, string> = { claude: "claude", codex: "codex", opencode: "opencode", antigravity: "agy" };

/** A small menu under a trigger (`up`: above it): ↑/↓ move, Esc closes back to the trigger, no key reaches the editor. */
export function Menu({
  label,
  up = false,
  width = "w-72",
  place = "left-0",
  row = false,
  shrink = false,
  seg,
  trigger,
  children,
}: {
  label: string;
  /** Makes it a segment of a `seg-track`, as the agent's tab in the column shared with the inspector. */
  seg?: string;
  up?: boolean;
  width?: string;
  /** Where the menu starts against its button, e.g. at the field's edge instead. */
  place?: string;
  /** `place` counts from the row of buttons the menu's own is in, wherever in it that is. */
  row?: boolean;
  /** The button may get narrower than its label, which it truncates. */
  shrink?: boolean;
  trigger: (p: { open: boolean; toggle: () => void; ref: React.RefObject<HTMLButtonElement | null> }) => ReactNode;
  children: (close: () => void) => ReactNode;
}) {
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const close = () => {
    setOpen(false);
    triggerRef.current?.focus();
  };
  useEffect(() => {
    if (!open) return;
    const items = [...(ref.current?.querySelectorAll<HTMLElement>("[role^=menuitem]") ?? [])];
    (items.find((el) => el.getAttribute("aria-checked") === "true") ?? items[0])?.focus();
    const outside = (e: PointerEvent) => !ref.current?.contains(e.target as Node) && setOpen(false);
    const esc = (e: globalThis.KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.stopPropagation();
      close();
    };
    window.addEventListener("pointerdown", outside);
    window.addEventListener("keydown", esc, true);
    return () => {
      window.removeEventListener("pointerdown", outside);
      window.removeEventListener("keydown", esc, true);
    };
  }, [open]);
  const fitAboveTrigger = (menu: HTMLDivElement | null) => {
    const panel = menu?.closest("aside");
    if (!up || !menu || !panel || !triggerRef.current) return;
    menu.style.maxHeight = `${triggerRef.current.getBoundingClientRect().top - panel.getBoundingClientRect().top - 16}px`;
  };
  const onKey = (e: KeyboardEvent<HTMLDivElement>) => {
    e.stopPropagation();
    if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
    e.preventDefault();
    const items = [...e.currentTarget.querySelectorAll<HTMLElement>("[role^=menuitem]")];
    const i = items.indexOf(document.activeElement as HTMLElement);
    items[(i + (e.key === "ArrowDown" ? 1 : items.length - 1)) % items.length]?.focus();
  };
  return (
    <div
      className={`${row ? "" : "relative"} ${shrink ? "min-w-0" : ""}`}
      data-seg={seg}
      ref={ref}
      onBlur={(e) => e.relatedTarget && !e.currentTarget.contains(e.relatedTarget) && setOpen(false)}
    >
      {trigger({ open, toggle: () => setOpen(!open), ref: triggerRef })}
      {open && (
        <div
          ref={fitAboveTrigger}
          data-exit
          role="menu"
          aria-label={label}
          onKeyDown={onKey}
          className={`overlay menu-in absolute flex flex-col overflow-y-auto ${place} z-50 rounded-xl p-1 ${width} ${up ? "bottom-9" : "top-9"} ${ORIGIN[`${up ? "bottom" : "top"}-${place?.includes("right") ? "right" : "left"}`]}`}
        >
          {children(close)}
        </div>
      )}
    </div>
  );
}

/** Where a menu grows from: the corner at its button. */
const ORIGIN: Record<string, string> = { "top-left": "origin-top-left", "top-right": "origin-top-right", "bottom-left": "origin-bottom-left", "bottom-right": "origin-bottom-right" };

/** `tall`: it has a second line, so it takes the height it needs. */
export function MenuItem({ checked, disabled, reason, tall = false, onClick, children }: { checked?: boolean; disabled?: boolean; reason?: string; tall?: boolean; onClick: () => void; children: ReactNode }) {
  return (
    <button
      type="button"
      role={checked === undefined ? "menuitem" : "menuitemradio"}
      aria-checked={checked}
      aria-disabled={disabled || undefined}
      title={disabled ? reason : undefined}
      onClick={
        disabled
          ? undefined
          : (e) => {
              chose(e.currentTarget);
              onClick();
            }
      }
      className={`flex w-full shrink-0 items-center gap-2 rounded-md px-2 text-left text-[13px] text-fg hover:bg-white/[.08] ${tall ? "" : "h-8"} aria-disabled:cursor-not-allowed aria-disabled:text-muted aria-disabled:hover:bg-transparent`}
    >
      <span className="flex w-4 shrink-0 justify-center">{checked && <Check size={14} className="text-accent" />}</span>
      {children}
    </button>
  );
}

/** The grip: drag it (or the header) to move the panel, click it to pick a place; arrows move a floating panel. */
export function PlaceMenu({ panel }: { panel: React.RefObject<HTMLElement | null> }) {
  const { mode, sideFits } = useDockLayout();
  return (
    <Menu
      label="Panel place"
      trigger={({ open, toggle, ref }) => (
        <button
          ref={ref}
          type="button"
          aria-label="Move panel"
          title={mode === "float" ? "Move panel: drag it, use the arrow keys, or click to dock it" : "Move panel: drag it, or click to pick a place"}
          aria-haspopup="menu"
          aria-expanded={open}
          onPointerDown={(e) => panel.current && startMove(e, panel.current, toggle)}
          onKeyDown={(e) => {
            if (e.key === "Enter" || e.key === " ") {
              e.preventDefault();
              toggle();
              return;
            }
            if (mode !== "float" || !e.key.startsWith("Arrow")) return;
            e.preventDefault();
            e.stopPropagation();
            const step = e.shiftKey ? 96 : 24;
            moveFloatBy(e.key === "ArrowLeft" ? -step : e.key === "ArrowRight" ? step : 0, e.key === "ArrowUp" ? -step : e.key === "ArrowDown" ? step : 0);
          }}
          className={`flex h-7 w-6 shrink-0 cursor-grab items-center justify-center rounded-md text-subtle transition-colors duration-[120ms] hover:bg-white/[.08] hover:text-fg active:cursor-grabbing ${open ? "bg-white/[.08] text-fg" : ""}`}
        >
          <GripVertical size={15} />
        </button>
      )}
    >
      {(close) =>
        (["right", "left", "inspector", "float"] as DockMode[]).map((m) => (
          <MenuItem
            key={m}
            checked={mode === m}
            disabled={(m === "left" || m === "right") && !sideFits}
            reason={TOO_NARROW}
            onClick={() => {
              useDock.setState({ mode: m, open: true });
              close();
            }}
          >
            {DOCK_LABELS[m]}
          </MenuItem>
        ))
      }
    </Menu>
  );
}

/** Signing in is how ChatGPT gets ready, so it is offered at once. */
function pickAgent(agent: AgentId) {
  chooseAgent(agent);
  if (agent === "chatgpt" && !planReady(useChatGpt.getState().status)) openChatGpt();
}

/** The agent's name, which opens the menu of agents. As the agent's `tab` of the column shared with the inspector, it opens the menu once chosen. */
function AgentMenu({ tab }: { tab?: { selected: boolean; onSelect: () => void } }) {
  const agents = useAgent((s) => s.agents);
  const agent = useAgent((s) => s.agent);
  const busy = useAgent((s) => s.status !== "idle");
  const chatgpt = useChatGpt((s) => s.status);
  const allowPrograms = useSandbox((s) => s.allowPrograms);
  const name = agentName(agent, agents);
  return (
    <Menu
      label="Agent"
      seg={tab && "ai"}
      shrink={!!tab}
      trigger={({ open, toggle, ref }) =>
        tab ? (
          <button
            ref={ref}
            type="button"
            role="tab"
            data-tab="ai"
            aria-selected={tab.selected}
            aria-haspopup={tab.selected ? "menu" : undefined}
            aria-expanded={tab.selected ? open : undefined}
            tabIndex={tab.selected ? 0 : -1}
            title={tab.selected ? "Choose the agent" : `Show ${name}`}
            onClick={tab.selected ? toggle : tab.onSelect}
            className={`relative flex h-7 max-w-full min-w-0 items-center gap-1 rounded-[7px] pr-1 pl-2 text-[12px] font-semibold transition-colors duration-[120ms] ease-out ${tab.selected ? "text-fg" : "text-muted hover:text-fg"}`}
          >
            <span className="truncate">{name.replace(/ Code$/, "")}</span>
            <ChevronDown size={13} className={`shrink-0 text-muted ${tab.selected ? "" : "invisible"}`} />
          </button>
        ) : (
          <button
            ref={ref}
            type="button"
            aria-haspopup="menu"
            aria-expanded={open}
            title="Choose the agent"
            onClick={toggle}
            className={`flex h-7 min-w-0 items-center gap-[5px] rounded-md px-1.5 text-[13px] font-semibold text-fg hover:bg-white/[.08] ${open ? "bg-white/[.08]" : ""}`}
          >
            <AgentMark agent={agent} />
            <span className="truncate">{name}</span>
            <ChevronDown size={13} className="shrink-0 text-tertiary" />
          </button>
        )
      }
    >
      {(close) => (
        <>
          {(agents ?? []).map((a) => (
            <MenuItem
              key={a.id}
              checked={a.id === agent}
              disabled={!a.path || busy}
              reason={!a.path ? missingAgent(a.id) : "Wait for the answer, or stop it"}
              onClick={() => {
                pickAgent(a.id);
                close();
              }}
            >
              <AgentMark agent={a.id} />
              <span className="flex-1">{agentName(a.id, agents)}</span>
              <span className="text-[12px] text-muted">{a.path ? (a.version ?? "Installed") : allowPrograms ? "Kept out by Flatpak" : "Not installed"}</span>
            </MenuItem>
          ))}
          <MenuItem
            checked={agent === "chatgpt"}
            disabled={busy}
            reason="Wait for the answer, or stop it"
            onClick={() => {
              pickAgent("chatgpt");
              close();
            }}
          >
            <AgentMark agent="chatgpt" />
            <span className="flex-1">ChatGPT</span>
            <span className="text-[12px] text-muted">{planReady(chatgpt) ? "Signed in" : chatgpt?.state === "signedIn" ? "Plan not allowed" : chatgpt ? "Not signed in" : ""}</span>
          </MenuItem>
          <div className="mx-1.5 my-1 h-px bg-white/[.08]" />
          <MenuItem
            onClick={() => {
              close();
              openChatGpt();
            }}
          >
            <ChatGptLogo size={14} className="text-muted" />
            ChatGPT account…
          </MenuItem>
          <MenuItem
            onClick={() => {
              close();
              openSettings("ai", "agents");
            }}
          >
            <Plug size={14} className="text-muted" />
            Connect an agent outside Nuzky…
          </MenuItem>
        </>
      )}
    </Menu>
  );
}

const COLUMNS: Column[] = ["ai", "inspector"];
/** The switch had the keyboard when it changed the column, so the switch drawn in the column's new header takes it. */
let switchFocused = false;

/** The switch of the column the AI shares with the inspector: the agent, whose tab opens its menu once chosen, and the inspector, with a dot while something is selected. */
function ColumnSwitch() {
  const column = useDock((s) => s.column);
  const selected = useEditor((s) => s.selection.length > 0 || s.cut !== null);
  const list = useRef<HTMLDivElement>(null);
  const set = (c: Column) => {
    switchFocused = !!list.current?.contains(document.activeElement);
    useDock.setState({ column: c });
  };
  // After the field, which takes focus as the conversation shows.
  useEffect(() => {
    if (switchFocused) requestAnimationFrame(() => list.current?.querySelector<HTMLElement>(`[data-tab="${useDock.getState().column}"]`)?.focus());
    switchFocused = false;
  }, []);
  const dot = selected && column === "ai";
  return (
    <div ref={list} role="tablist" aria-label="Column" onKeyDown={tabListKeys(COLUMNS, column, set)} className="seg-track relative flex min-w-0 shrink items-center gap-0.5 rounded-[9px] p-0.5">
      <SegThumb value={column} className="rounded-[7px]" />
      <AgentMenu tab={{ selected: column === "ai", onSelect: () => set("ai") }} />
      <button
        type="button"
        role="tab"
        data-tab="inspector"
        data-seg="inspector"
        aria-selected={column === "inspector"}
        aria-label={dot ? "Inspector, something is selected" : "Inspector"}
        tabIndex={column === "inspector" ? 0 : -1}
        onClick={() => set("inspector")}
        className={`relative flex h-7 shrink-0 items-center gap-1 rounded-[7px] px-2 text-[12px] font-semibold transition-colors duration-[120ms] ease-out ${column === "inspector" ? "text-fg" : "text-muted hover:text-fg"}`}
      >
        Inspector
        {dot && <span aria-hidden className="h-1.5 w-1.5 rounded-full bg-accent" />}
      </button>
    </div>
  );
}

/** The header of the column the AI shares with the inspector while it shows the inspector: the grip, the switch and Close AI. */
export function SharedColumnHeader({ panel }: { panel: React.RefObject<HTMLElement | null> }) {
  const { withKey } = useKeyLabels();
  const move = (e: React.PointerEvent) => panel.current && startMove(e, panel.current);
  return (
    <header onPointerDown={(e) => e.target === e.currentTarget && move(e)} className="flex h-12 shrink-0 items-center gap-0.5 border-b border-white/[.07] pr-2 pl-1.5">
      <PlaceMenu panel={panel} />
      <ColumnSwitch />
      <span className="flex-1 cursor-grab self-stretch" onPointerDown={move} />
      <IconButton label={withKey("Close AI", "aiPanel")} onClick={() => useDock.setState({ open: false })} className="h-7 w-7" quiet>
        <X size={15} />
      </IconButton>
    </header>
  );
}

const minus = (text: string) => text.replace(/(^|[\s(])-(?=\d)/g, "$1\u2212");

const STEP_ICON: Record<Step["status"], ReactNode> = {
  running: <Loader2 size={14} className="animate-spin text-accent" />,
  done: <Check size={14} className="text-ok" />,
  retrying: <RotateCw size={14} className="text-muted" />,
  skipped: <Minus size={14} className="text-muted" />,
  failed: <AlertCircle size={14} className="text-danger" />,
  stopped: <CircleStop size={14} className="text-muted" />,
  interrupted: <CircleStop size={14} className="text-muted" />,
};

export const STEP_ROW = "grid min-h-[24px] grid-cols-[18px_auto_minmax(0,1fr)] items-center gap-x-1.5";

export function Steps({ steps, collapsed }: { steps: Step[]; collapsed: boolean }) {
  const [open, setOpen] = useState(!collapsed);
  useEffect(() => setOpen(!collapsed), [collapsed]);
  const rows = grouped(steps);
  if (!open)
    return (
      <button type="button" onClick={() => setOpen(true)} className="-ml-1 flex items-center gap-1 self-start rounded-md px-1 py-0.5 text-[12px] text-tertiary hover:bg-white/[.06] hover:text-fg">
        <ChevronRight size={14} />
        {rows.length === 1 ? "1 step" : `${rows.length} steps`}
      </button>
    );
  return (
    <ol className="flex flex-col border-y border-white/[.06] py-1.5" aria-label="Steps">
      {rows.map((s) => (
        <li key={s.id} className="flex h-[26px] items-center gap-2 text-[12px]">
          <span className="flex w-3.5 shrink-0 justify-center">{STEP_ICON[s.status]}</span>
          <span className={`min-w-0 shrink truncate ${s.status === "running" ? "font-medium text-fg" : "text-secondary"}`} title={s.title}>
            {s.title}
          </span>
          <span className="tabular ml-auto min-w-0 truncate pl-2 text-right text-tertiary" title={s.detail ?? undefined}>
            {rowDetail(s)}
          </span>
        </li>
      ))}
    </ol>
  );
}

function Options({ item, past }: { item: Extract<ChatItem, { kind: "options" }>; past: boolean }) {
  const busy = useAgent((s) => s.status !== "idle");
  return (
    <div className="flex flex-col gap-1.5 [overflow-wrap:anywhere]" role="group" aria-label={item.question ?? "Options"}>
      {item.question && <p className="mb-2 leading-[20px] text-fg/[.94]">{item.question}</p>}
      {item.options.map((o) => {
        const chosen = item.chosen === o.label;
        const off = item.chosen !== null || busy || past;
        return (
          <button
            key={o.label}
            type="button"
            aria-disabled={off || undefined}
            aria-pressed={chosen}
            title={off && !chosen ? (item.chosen ? "Already answered" : past ? "From an earlier visit. Write your answer below." : "Wait for the answer, or stop it") : undefined}
            onClick={off ? undefined : () => choose(item.id, o.label)}
            className={`flex items-center gap-2.5 rounded-[10px] px-3 py-2 text-left transition-colors duration-[120ms] ${
              chosen ? "bg-accent-strong/[.18] shadow-[inset_0_0_0_1px_rgb(41_151_255/.6)]" : off ? "cursor-not-allowed bg-raised opacity-50" : "bg-raised hover:bg-[#35353a]"
            }`}
          >
            <span className="flex min-w-0 flex-1 flex-col items-start gap-0.5">
              <span className="text-[13px] font-medium text-fg">{o.label}</span>
              {o.detail && <span className="text-[12px] leading-[17px] text-muted">{o.detail}</span>}
            </span>
            {chosen && <Check size={15} className="shrink-0 text-accent-light" />}
          </button>
        );
      })}
    </div>
  );
}

export function ChangeRow({ change, undone, past }: { change: RunChange; undone: boolean; past: boolean }) {
  // Recomputed when the project changes, never with the playhead while playing.
  const project = useEditor((s) => s.snap?.project);
  const ids = useMemo(() => {
    const all = new Set(project?.tracks.flatMap((t) => t.clips.map((c) => c.id)));
    return change.clipIds.filter((id) => all.has(id));
  }, [project, change]);
  // The clips and times of an earlier visit may be gone since.
  const elsewhere = useEditor((s) => !!change.timelineId && !!s.snap?.timelines.some((t) => t.id === change.timelineId && !t.open));
  const go = !undone && !past && (elsewhere || ids.length > 0 || change.atUs !== null);
  const show = async () => {
    if (elsewhere && !(await openTimeline(change.timelineId!))) return;
    const s = useEditor.getState();
    const there = new Set(s.snap?.project.tracks.flatMap((t) => t.clips.map((c) => c.id)));
    if (change.clipIds.length) s.select(change.clipIds.filter((id) => there.has(id)));
    if (change.atUs !== null) s.seek(change.atUs);
  };
  return (
    <li>
      <button
        type="button"
        disabled={!go}
        onClick={() => void show()}
        title={go ? "Show it on the timeline" : undefined}
        className={`flex w-full items-start gap-2 rounded-md py-0.5 pr-1.5 pl-[29px] text-left text-[12px] leading-[15px] enabled:hover:bg-white/[.06] disabled:cursor-default ${undone ? "text-fg/45" : "text-secondary"}`}
      >
        <span className="min-w-0 flex-1 break-words">
          {minus(change.text).split(/([\u2212-]?\d[\d.,]* (?:ms|s|dB)\b)/).map((part, i) => (i % 2 ? <span key={i} className="whitespace-nowrap">{part}</span> : part))}
        </span>
        {/* A time says where a change is; one at the very start says nothing the list does not. */}
        {change.atUs !== null && change.atUs >= 500_000 && <span className={`tabular shrink-0 ${undone ? "" : "text-tertiary"}`}>{formatTime(change.atUs)}</span>}
      </button>
    </li>
  );
}

const CARD_PILL = "h-6 bg-white/[.07]! px-[9px]! text-[12px] font-medium hover:bg-white/[.12]! aria-disabled:hover:bg-white/[.07]!";

/** `past`: from an earlier visit, which this session's Undo cannot take back; Versions can. */
function RunCard({ item, past }: { item: Extract<ChatItem, { kind: "run" }>; past: boolean }) {
  const newest = useEditor((s) => s.snap?.undoRun === item.runId);
  const locked = useEditor((s) => !!s.aiRun || s.comparing !== null);
  const label = item.undone ? `Undone: ${item.label}` : item.stopped ? `Stopped: ${item.label}` : item.label;
  return (
    <div data-run-card className="flex flex-col gap-2 rounded-[10px] border border-white/[.04] bg-white/[.04] p-3">
      <div className="flex items-center gap-2">
        {item.undone ? (
          <Undo2 size={15} className="shrink-0 text-muted" />
        ) : item.stopped ? (
          <CircleStop size={15} className="shrink-0 text-muted" />
        ) : (
          <CheckCircle2 size={15} className="shrink-0 text-ok" />
        )}
        <span className="min-w-0 flex-1 truncate text-[13px] font-semibold text-fg" title={label}>
          {label}
        </span>
        {item.changed && !item.undone && !past && (
          <Button
            variant="plain"
            pill
            className={`${CARD_PILL} shrink-0 gap-[5px]`}
            disabled={!newest || locked}
            disabledReason={locked ? "Finish what is open first." : "Later changes are on top of this. Undo them first."}
            title="Undo everything the AI did for this message"
            onClick={() => undoRun(item.runId!)}
          >
            <Undo2 size={12} className="text-secondary" /> Undo
          </Button>
        )}
      </div>
      {item.changes && item.changes.length > 0 ? (
        <ul className="-mx-1.5 flex flex-col gap-1" aria-label="What changed">
          {item.changes.map((c, i) => (
            <ChangeRow key={i} change={c} undone={!!item.undone} past={past} />
          ))}
        </ul>
      ) : (
        !item.changed && !past && <p className="text-[12px] text-muted">Nothing in the project changed.</p>
      )}
      {item.runId && item.cut && !item.undone && (
        <Button
          variant="plain"
          pill
          className={`${CARD_PILL} mt-0.5 ml-[23px] gap-1.5 self-start`}
          title="A short vertical video of how this run cut the video"
          onClick={() => openRecap(item.runId)}
        >
          <Clapperboard size={13} className="text-secondary" /> Export recap…
        </Button>
      )}
    </div>
  );
}

/** `last`: the conversation ends with it, so its way on takes focus when it has only one. */
function ErrorNotice({ code, message, retryText, retryAttachments, retryTask, last = false }: { code: AgentErrorCode; message: string; retryText?: string; retryAttachments?: Attachment[]; retryTask?: AiTask; last?: boolean }) {
  const actions = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (last && code === "SESSION_GONE") actions.current?.querySelector("button")?.focus();
  }, [last, code]);
  const agents = useAgent((s) => s.agents);
  const agent = useAgent((s) => s.agent);
  const chatgptReady = useChatGpt((s) => planReady(s.status));
  const name = agentName(agent, agents);
  const allowPrograms = useSandbox((s) => s.allowPrograms);
  const other = agents?.find((a) => a.id !== agent && a.path)?.id ?? (agent !== "chatgpt" && chatgptReady ? "chatgpt" : undefined);
  const retry = (
    <Button className="h-7 px-2.5 text-[12px]" onClick={() => void (retryText !== undefined ? send(retryText, undefined, retryAttachments ?? [], retryTask) : send())}>
      Try again
    </Button>
  );
  const switchTo = other && (
    <Button variant="ghost" className="h-7 px-2.5 text-[12px]" title="Starts a new conversation; your message stays" onClick={() => chooseAgent(other)}>
      Ask {agentName(other, agents)} instead
    </Button>
  );
  const button = (label: ReactNode, onClick: () => void) => (
    <Button variant="primary" className="h-7 px-2.5 text-[12px]" onClick={onClick}>
      {label}
    </Button>
  );
  const term = (text: string) => <code className="rounded bg-white/[.08] px-1">{text}</code>;
  const cmd = agent === "chatgpt" ? null : term(COMMAND[agent]);
  const signIn =
    agent === "antigravity" ? (
      <>run {cmd} and sign in with Google</>
    ) : agent === "codex" ? (
      <>run {term("codex login")} and choose Sign in with ChatGPT</>
    ) : agent === "opencode" ? (
      <>run {term("opencode auth login")} and sign in to a provider (its free models work only in OpenCode itself)</>
    ) : (
      <>run {cmd} and sign in</>
    );
  // A message that failed after the agent began answering stays in the conversation, with Try again, not in the field.
  const kept = retryText !== undefined ? message : <>{message} Your message is still here.</>;
  const [icon, title, body, buttons]: [ReactNode, string, ReactNode, ReactNode] =
    code === "SESSION_GONE"
      ? [
          <AlertTriangle size={16} className="text-warn" />,
          agent === "chatgpt" ? "This chat is too long for ChatGPT" : `${name} no longer has this chat`,
          agent === "chatgpt" ? message : "It clears old chats after a while, so it can't pick this one up. Start a new chat with your message; this one stays here to read.",
          button("New chat with this message", () => {
            newChat();
            // A message ChatGPT began answering stays in the old chat, so the new one starts with it in the field.
            if (retryText !== undefined) {
              const { draft, attachments } = useAgent.getState();
              useAgent.setState({ draft: [retryText, draft].filter(Boolean).join("\n"), attachments: [...(retryAttachments ?? []), ...attachments] });
            }
            document.querySelector<HTMLTextAreaElement>('aside[aria-label="AI"] textarea')?.focus();
          }),
        ]
      : agent === "chatgpt"
      ? code === "NOT_SIGNED_IN"
        ? [<AlertCircle size={16} className="text-danger" />, "ChatGPT isn't signed in.", kept, <>{button("Sign in…", continueWithChatGpt)}{retry}{switchTo}</>]
        : code === "USAGE_LIMIT"
          ? [
              // OpenAI asks to keep ChatGPT's identity on its usage-limit message.
              <ChatGptLogo size={16} className="text-warn" />,
              "ChatGPT can't run on your plan right now.",
              kept,
              <>{button(<>Manage usage <ExternalLink size={12} /></>, () => openWebPage("chatGptUsage"))}{retry}{switchTo}</>,
            ]
          : code === "PLAN_UNAVAILABLE"
            ? [<AlertTriangle size={16} className="text-warn" />, "Nuzky can't use your ChatGPT plan.", kept, <>{button("ChatGPT account…", openChatGpt)}{switchTo}</>]
            : [<AlertCircle size={16} className="text-danger" />, "ChatGPT stopped with an error.", <Failure message={message} />, retry]
      : code === "NOT_SIGNED_IN"
      ? [<AlertCircle size={16} className="text-danger" />, `${name} isn't signed in.`, <>Open a terminal, {signIn}. Your message is still here.</>, <>{retry}{switchTo}</>]
      : code === "USAGE_LIMIT"
        ? [<AlertTriangle size={16} className="text-warn" />, `${name} usage limit reached.`, <>{message} The limit comes from your plan, not from Nuzky. Your message is still here.</>, switchTo]
        : code === "NOT_INSTALLED" && allowPrograms
          ? [
              <AlertCircle size={16} className="text-danger" />,
              `${missingAgent(agent)}.`,
              <>
                To let it, run this in a terminal, then quit and open Nuzky again. Your message is still here.
                <Command parts={allowPrograms.split(" ")} />
              </>,
              switchTo,
            ]
        : code === "NOT_INSTALLED"
          ? [
              <AlertCircle size={16} className="text-danger" />,
              `${name} isn't installed.`,
              <>Install it and sign in from a terminal. Your message is still here.</>,
              <Button className="h-7 px-2.5 text-[12px]" onClick={() => openWebPage(INSTALL[agent as CliAgentId])}>
                Install <ExternalLink size={12} />
              </Button>,
            ]
          : [<AlertCircle size={16} className="text-danger" />, `${name} stopped with an error.`, <Failure message={message} cmd={cmd} />, retry];
  return (
    <div role="alert" className="grid grid-cols-[20px_1fr] gap-2 rounded-[10px] bg-raised p-3 text-[12px] leading-[18px] text-fg/85">
      <span className="pt-px">{icon}</span>
      <div className="flex min-w-0 flex-col gap-0.5">
        <span className="text-[13px] font-semibold text-fg">{title}</span>
        <span className="flex flex-col items-start [overflow-wrap:anywhere]">
          <span>{body}</span>
        </span>
        {buttons && (
          <div ref={actions} className="mt-2 flex flex-wrap gap-1.5">
            {buttons}
          </div>
        )}
      </div>
    </div>
  );
}

/** The first line of what went wrong and what to do; the agent's own lines behind Details. `cmd`: the agent to run in a terminal to see why. */
function Failure({ message, cmd }: { message: string; cmd?: ReactNode }) {
  const [open, setOpen] = useState(false);
  const [first, ...rest] = message.trim().split("\n");
  return (
    <>
      <span className={open ? undefined : "line-clamp-2"}>{first}</span> {cmd ? <>Try again; if it keeps failing, run {cmd} in a terminal to see why.</> : "Try again."}
      {rest.length > 0 &&
        (open ? (
          <pre className="mt-1.5 max-h-40 overflow-auto whitespace-pre-wrap rounded-md bg-white/[.06] px-2 py-1.5 text-[11px] leading-[16px] text-muted">{rest.join("\n")}</pre>
        ) : (
          <button type="button" onClick={() => setOpen(true)} className="mt-1 self-start text-[12px] text-accent hover:underline">
            Details
          </button>
        ))}
    </>
  );
}

const CUT_LIKE = "Cut like a video you like…";
const NOIR = "Edit it in the Noir look";
const NOIR_REQUEST = "Edit the whole video in the Noir look, with #E8152E as the accent";
const STARTERS: [ReactNode, string][] = [
  [<Scissors size={14} />, "Cut retakes and long pauses"],
  [<Captions size={14} />, "Add captions"],
  [<Download size={14} />, "Make a reel and export it"],
  // The accent stands in the field, so it can be changed before it is sent.
  [<Contrast size={14} />, NOIR],
  // Puts its chip in the field rather than its text: the agent then gets the MCP prompt `thumbnail`.
  [<ImageIcon size={14} />, "Make a thumbnail"],
  // Opens Cut like a video, which measures a video the user likes and puts the request in the field.
  [<Clapperboard size={14} />, CUT_LIKE],
];
/** First for a project opened from a CapCut draft; it puts the whole request in the field. */
const DRAFT_STARTER: [ReactNode, string] = [<Sparkles size={14} />, "Finish this draft in my style"];
/** First while a project made from a template has empty shots. */
const FILL_STARTER: [ReactNode, string] = [<LayoutTemplate size={14} />, "Fill the empty shots"];
const STYLE_STARTERS: [ReactNode, string][] = [
  [<MessageSquareText size={14} />, "What do you cut in my videos, and why?"],
  [<MessageSquareText size={14} />, "Never cut my sign-off at the end"],
  [<MessageSquareText size={14} />, "Leave my pauses a bit longer"],
];

/** What the panel is about; on the Your style page, the creator's style. */
const About = createContext<AiAbout>("project");

/** ChatGPT chosen but not ready: signing in, or allowing the plan, is the way on. Without an agent installed, how to get one or Gemini too. */
function ChatGptSignIn() {
  const agents = useAgent((s) => s.agents) ?? [];
  const signedIn = useChatGpt((s) => s.status?.state === "signedIn");
  const allowPrograms = useSandbox((s) => s.allowPrograms);
  return (
    <div className="my-auto flex flex-col items-start px-1">
      <h3 className="text-[15px] font-semibold text-fg">{signedIn ? "Allow Nuzky to use your ChatGPT plan" : "Use your ChatGPT plan"}</h3>
      <p className="mb-3 mt-1.5 text-[12px] leading-[18px] text-muted">
        {signedIn
          ? "Continue with ChatGPT and allow it when the browser asks. If a work or school workspace blocks it, sign out in ChatGPT account… and use a personal account."
          : "Sign in with ChatGPT, and ChatGPT edits your video right here. What it uses counts toward your ChatGPT plan's usage limits."}
      </p>
      <ContinueButton onClick={continueWithChatGpt} />
      {allowPrograms ? (
        <div className="mt-6 w-full">
          <p className="text-[12px] leading-[18px] text-muted">
            Or use Claude Code, Codex, OpenCode or Gemini here. Flatpak keeps Nuzky from starting programs on your computer. To let it, run this in a terminal, then quit and open Nuzky again.
          </p>
          <Command parts={allowPrograms.split(" ")} />
        </div>
      ) : !agents.some((a) => a.path) && (
        <div className="mt-6 flex w-full flex-col">
          <p className="mb-1.5 text-[12px] leading-[18px] text-muted">Or use Claude Code, Codex, OpenCode or Gemini: install one, sign in from your terminal, then check again.</p>
          {agents.map((a) => (
            <div key={a.id} className="flex h-9 items-center gap-2.5 border-t border-white/[.07] text-[13px]">
              <AgentMark agent={a.id} />
              <span className="flex-1">{agentName(a.id, agents)}</span>
              <Button variant="ghost" className="h-7 px-2 text-[12px] text-accent" onClick={() => openWebPage(INSTALL[a.id])}>
                Install <ExternalLink size={12} />
              </Button>
            </div>
          ))}
          <Button className="mt-3 h-7 self-start px-2.5 text-[12px]" onClick={() => void loadAgents()}>
            <RefreshCw size={13} /> Check again
          </Button>
        </div>
      )}
    </div>
  );
}

/** In the intro, before the request is sent: the pauses it is about, at the timeline's scale. */
function PausesLeft() {
  const left = useMove()?.left ?? [];
  const total = left.reduce((us, p) => us + p.endUs - p.startUs, 0);
  /** The widest a second is drawn for all of them to stand in one row. */
  const pps = Math.min(28, (290 - 4 * Math.min(left.length, 24)) / Math.max(1, total / 1e6));
  if (left.length === 0) return null;
  return (
    <div className="mt-auto flex flex-col gap-2.5 pb-1.5">
      <div aria-hidden className="flex flex-wrap gap-1">
        {left.slice(0, 24).map((p) => (
          <span key={p.key} className="h-7 rounded-[4px] border-[1.25px] border-dashed border-white/50" style={{ width: Math.max(8, ((p.endUs - p.startUs) / 1e6) * pps) }} />
        ))}
      </div>
      <p className="tabular text-[13px] text-muted">
        {left.length} {left.length === 1 ? "pause" : "pauses"} left, {formatDuration(total)}
      </p>
    </div>
  );
}

function Empty() {
  const about = useContext(About);
  const intro = useIntroRuns() && about === "project";
  const agents = useAgent((s) => s.agents);
  const agent = useAgent((s) => s.agent);
  const chatgptReady = useChatGpt((s) => planReady(s.status));
  const error = useAgent((s) => s.agentsError);
  const blocked = useEditor((s) => !!s.aiRun);
  const draft = useEditor((s) => !!s.snap?.project.imported) && about === "project";
  const unfilled = useEditor((s) => !!s.snap && emptyShots(s.snap.project).length > 0);
  if (intro) return <PausesLeft />;
  if (error) return <div className="mt-auto"><ErrorNotice code="AGENT_FAILED" message={error} /></div>;
  if (agents === null) return <p className="mt-auto px-1 text-[12px] text-muted">Looking for your AI…</p>;
  if (agent === "chatgpt" && !chatgptReady) return <ChatGptSignIn />;
  return (
    <div className="mt-auto flex flex-col gap-0.5">
      <p className="mb-2 px-2 text-[12px] text-muted">
        {about === "style" ? "Tell the AI how you edit. Once you agree, your style changes here at once, with Undo." : "Edits show up live. One Undo takes back all it did for a message, unless you edit in between."}
      </p>
      {(about === "style" ? STYLE_STARTERS : draft ? [DRAFT_STARTER, ...STARTERS] : unfilled ? [FILL_STARTER, ...STARTERS] : STARTERS).map(([icon, text]) => (
        <button
          key={text}
          type="button"
          aria-disabled={blocked || undefined}
          title={blocked ? "Another agent is editing" : "Put this in the field, to send or change"}
          onClick={
            blocked
              ? undefined
              : (e) => {
                  if (text === "Make a thumbnail") makeThumbnail();
                  else if (text === CUT_LIKE) return openTemplate();
                  else useAgent.setState({ draft: text === DRAFT_STARTER[1] ? FINISH_DRAFT : text === FILL_STARTER[1] ? FILL_WITH_AI : text === NOIR ? NOIR_REQUEST : text });
                  // The field of this panel: the editor's stays mounted behind the home screen.
                  e.currentTarget.closest("aside")?.querySelector("textarea")?.focus();
                }
          }
          className="flex h-8 items-center gap-2.5 rounded-md px-2 text-left text-[13px] text-fg hover:bg-white/[.08] aria-disabled:cursor-not-allowed aria-disabled:opacity-40 aria-disabled:hover:bg-transparent [&>svg]:text-muted"
        >
          {icon}
          {text}
        </button>
      ))}
    </div>
  );
}

/** What went with a message, as small pictures; a video is marked as one. */
function Attached({ attachments }: { attachments: Attachment[] }) {
  return (
    <div className="flex flex-wrap justify-end gap-1.5">
      {attachments.map((a) => (
        <div key={a.path} title={a.name} aria-label={`${a.kind === "video" ? "Video" : "Picture"} ${a.name}`} role="img" className="relative h-16 overflow-hidden rounded-[10px] bg-raised">
          {a.preview ? (
            <img src={a.preview} alt="" className="h-full min-w-16 max-w-[120px] object-cover" />
          ) : (
            <span className="flex h-full w-16 items-center justify-center text-muted">{a.kind === "video" ? <Film size={16} /> : <ImageIcon size={16} />}</span>
          )}
          {a.kind === "video" && a.preview && (
            <span className="absolute bottom-1 left-1 flex h-4 w-4 items-center justify-center rounded bg-black/60 text-white">
              <Film size={10} />
            </span>
          )}
        </div>
      ))}
    </div>
  );
}

function CopyButton({ text, label, shown = false, className = "" }: { text: string; label: string; shown?: boolean; className?: string }) {
  const [copied, setCopied] = useState(false);
  useEffect(() => {
    if (!copied) return;
    const id = window.setTimeout(() => setCopied(false), 1500);
    return () => window.clearTimeout(id);
  }, [copied]);
  const copy = () =>
    copyText(text, "The clipboard is not available here.").then(
      () => setCopied(true),
      (e: Error) => useEditor.getState().toast({ kind: "error", text: e.message }),
    );
  return (
    <IconButton
      label={copied ? "Copied" : label}
      onClick={() => void copy()}
      className={`h-6 w-6 shrink-0 focus-visible:opacity-100 group-hover:opacity-100 ${copied || shown ? "opacity-100" : "opacity-0"} ${className}`}
    >
      {copied ? <Check size={13} className="text-ok" /> : <Copy size={13} />}
    </IconButton>
  );
}

function SentContext({ context }: { context: string }) {
  const { lead, name, time, team } = contextParts(context);
  return (
    <div className="tabular flex max-w-full flex-wrap justify-end text-[11px] font-medium whitespace-pre text-tertiary">
      {lead && <span>{lead}</span>}
      <span className="flex max-w-full min-w-0">
        <span className="min-w-0 truncate" title={name}>
          {name}
        </span>
        {time && <span className="shrink-0">{time}</span>}
      </span>
      {team && <span>{team}</span>}
    </div>
  );
}

function UserMessage({ text, context, attachments }: { text: string; context: string | null; attachments?: Attachment[] }) {
  return (
    <div className="group flex max-w-[88%] flex-col items-end gap-[5px] self-end">
      {attachments?.length ? <Attached attachments={attachments} /> : null}
      {text && (
        <div className="flex max-w-full items-end gap-1">
          <CopyButton text={text} label="Copy message" />
          <div className="min-w-0 select-text whitespace-pre-wrap break-words rounded-[14px] rounded-br-[4px] bg-raised px-3 py-[9px] leading-[20px] text-fg">{text}</div>
        </div>
      )}
      {context && <SentContext context={context} />}
    </div>
  );
}

export function Item({ item, collapsed, past, last }: { item: ChatItem; collapsed: boolean; past: boolean; last: boolean }) {
  switch (item.kind) {
    case "user":
      return <UserMessage text={item.text} context={item.context} attachments={item.attachments} />;
    case "agent":
      return (
        <div className="max-w-full select-text break-words leading-[20px] text-fg/[.94]">
          <Markdown text={item.text} />
        </div>
      );
    case "steps":
      return <Steps steps={item.steps} collapsed={collapsed} />;
    case "options":
      return <Options item={item} past={past} />;
    case "team":
      return <TeamDone team={item} />;
    case "looks":
      return <LooksCard item={item} past={past} />;
    case "run":
      return <RunCard item={item} past={past} />;
    case "stopped":
      return (
        <div className="flex items-center gap-2 rounded-[10px] bg-raised p-3 text-[12px]">
          <CircleStop size={16} className="text-muted" />
          <span className="text-[13px] font-semibold text-fg">Stopped</span>
          <span className="text-muted">Nothing changed</span>
        </div>
      );
    case "error":
      return <ErrorNotice code={item.code} message={item.message} retryText={item.retry} retryAttachments={item.retryAttachments} retryTask={item.retryTask} last={last} />;
  }
}

/** The card's icon for each model an agent may wait for, and what its download is called. */
const MODELS = {
  vision: { icon: ScanFace, downloading: "Downloading face and person models" },
  scene: { icon: ScanEye, downloading: "Downloading the scene model" },
  separation: { icon: AudioWaveform, downloading: "Downloading the voice separation model" },
  enhance: { icon: Sparkles, downloading: "Downloading the enhancing model" },
  object: { icon: Brush, downloading: "Downloading the object model" },
  voice: { icon: Speech, downloading: "Downloading the voice" },
} as const;

const ASKED = { vision: "visionModelQuestion", scene: "sceneModelQuestion", separation: "separationModelQuestion", enhance: "enhanceModelQuestion", object: "objectModelQuestion", voice: "voiceModelQuestion" } as const;
const GETTING = { vision: "visionModelJob", scene: "sceneModelJob", separation: "separationModelJob", enhance: "enhanceModelJob", object: "objectModelJob", voice: "voiceModelJob" } as const;
const MODEL_KINDS = Object.keys(ASKED) as (keyof typeof ASKED)[];

/** An agent's job waits for the face and person, the scene, the voice separation or the enhancing model, or for a voice: Download here, and the agent goes on once they are in. */
function ModelsQuestion({ kind }: { kind: keyof typeof MODELS }) {
  const question = useEditor((s) => (s[ASKED[kind]]?.voice?.terms ? null : s[ASKED[kind]]));
  const job = useEditor((s) => {
    const id = s[GETTING[kind]];
    return id ? s.jobs[id] : undefined;
  });
  const running = job?.status === "running";
  const card = useRef<HTMLDivElement>(null);
  const copy = MODELS[kind];
  // Download and Not now go away when pressed; the focus goes to Stop, or back to the field.
  useEffect(() => {
    if (document.activeElement !== document.body) return;
    if (running) card.current?.querySelector("button")?.focus();
    else if (!question) document.querySelector<HTMLElement>("aside[aria-label=AI] textarea")?.focus();
  }, [running, question]);
  if (question)
    return (
      <div role="group" aria-labelledby={`${kind}-question-title`} className="grid grid-cols-[20px_1fr] gap-2 rounded-[10px] bg-raised p-3 text-[12px] leading-[18px] text-fg/85">
        <copy.icon size={16} className="mt-px text-accent" />
        <div className="flex min-w-0 flex-col gap-0.5">
          <span id={`${kind}-question-title`} className="text-[13px] font-semibold text-fg">
            {questionTitle(kind, question)}
          </span>
          <span>{questionNeed(kind)}</span>
          {/* The agent waits for this answer, so the AI lock does not hold it. */}
          <LockReason.Provider value={null}>
            {question.voice && <VoiceDetails voice={question.voice} />}
            <div className="mt-2 flex flex-wrap gap-1.5">
              <Button variant="primary" className="h-7 px-2.5 text-[12px]" onClick={() => void answerModelQuestion(kind, true)}>
                Download {formatBytes((question.sizeMb ?? 0) * 1e6)}
              </Button>
              <Button variant="ghost" className="h-7 px-2.5 text-[12px]" onClick={() => void answerModelQuestion(kind, false)}>
                Not now
              </Button>
            </div>
          </LockReason.Provider>
        </div>
      </div>
    );
  if (!running) return null;
  return (
    <div ref={card} className="flex flex-col gap-1.5 rounded-[10px] bg-raised p-3 text-[12px]" role="status">
      <div className="flex items-center gap-2">
        <Loader2 size={13} className="shrink-0 animate-spin text-accent" />
        <span className="min-w-0 flex-1 truncate text-fg">{copy.downloading}</span>
        {job.progress > 0 && <span className="tabular text-muted">{Math.round(job.progress * 100)}%</span>}
        <LockReason.Provider value={null}>
          <Button className="h-6 px-2 text-[12px]" title={`The AI goes on without ${kind === "vision" ? "them" : "it"}`} onClick={() => void api.cancelJob(job.id)}>
            Stop
          </Button>
        </LockReason.Provider>
      </div>
      <ProgressBar value={job.progress} label={copy.downloading} />
    </div>
  );
}

/** "Today 10:42", "Yesterday 21:47", "Monday 09:15", "Sep 28 18:02". */
function dayAndTime(ms: number) {
  const time = new Date(ms).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
  const today = new Date(ms).toDateString() === new Date().toDateString();
  return `${today ? "Today" : whenLabel(ms)} ${time}`;
}

function Separator({ children }: { children: ReactNode }) {
  return (
    <div className="flex items-center gap-2.5 text-[12px] text-tertiary" role="separator">
      <span className="h-px flex-1 bg-white/[.06]" />
      {children}
      <span className="h-px flex-1 bg-white/[.06]" />
    </div>
  );
}

function Conversation() {
  const items = useAgent((s) => s.items);
  const visionQuestion = useEditor((s) => s.visionModelQuestion);
  const sceneQuestion = useEditor((s) => s.sceneModelQuestion);
  const separationQuestion = useEditor((s) => s.separationModelQuestion);
  const enhanceQuestion = useEditor((s) => s.enhanceModelQuestion);
  const objectQuestion = useEditor((s) => s.objectModelQuestion);
  const voiceQuestion = useEditor((s) => s.voiceModelQuestion);
  // The editor's conversation asks for the face and person models and the scene model; Your style's is about the style.
  const project = useContext(About) === "project";
  useEffect(() => {
    if (!project) return;
    useEditor.setState((s) => ({ aiChats: s.aiChats + 1 }));
    return () => useEditor.setState((s) => ({ aiChats: s.aiChats - 1 }));
  }, [project]);
  const pastCount = useAgent((s) => s.pastCount);
  const working = useAgent((s) => s.status !== "idle");
  const startedAt = useAgent((s) => s.startedAt);
  const scroller = useRef<HTMLDivElement>(null);
  const pinned = useRef(true);
  const modelCard = useEditor((s) => MODEL_KINDS.some((kind) => s[ASKED[kind]] || s.jobs[s[GETTING[kind]] ?? ""]?.status === "running"));
  const hasLatest = items.length > 0 || (project && modelCard);
  // The timeline, the preview and buttons take the pointer without clearing the page's text selection, which would keep Cmd+C on the chat text.
  useEffect(() => {
    const dropChatSelection = (e: PointerEvent) => {
      const el = scroller.current;
      let item = window.getSelection()?.anchorNode ?? null;
      while (el && item && item.parentNode !== el) item = item.parentNode;
      if (el && item && !item.contains(e.target as Node)) window.getSelection()?.removeAllRanges();
    };
    window.addEventListener("pointerdown", dropChatSelection, true);
    return () => window.removeEventListener("pointerdown", dropChatSelection, true);
  }, []);
  const [scrolledUp, setScrolledUp] = useState(false);
  useLayoutEffect(() => {
    const el = scroller.current;
    if (el && hasLatest && pinned.current) el.scrollTop = el.scrollHeight;
  }, [hasLatest, items, visionQuestion, sceneQuestion, separationQuestion, enhanceQuestion, objectQuestion, voiceQuestion, working]);
  const member = useAgent((s) => s.member);
  // Another agent's tab opens at what it does now.
  useLayoutEffect(() => {
    pinned.current = true;
    setScrolledUp(false);
    if (scroller.current) scroller.current.scrollTop = hasLatest ? scroller.current.scrollHeight : 0;
  }, [member, hasLatest]);
  useEffect(() => {
    const el = scroller.current;
    if (!el || !hasLatest) return;
    const keepBottom = new ResizeObserver(() => {
      if (pinned.current) el.scrollTop = el.scrollHeight;
    });
    keepBottom.observe(el);
    return () => keepBottom.disconnect();
  }, [hasLatest]);
  const toLatest = () => {
    const el = scroller.current;
    if (el) el.scrollTop = el.scrollHeight;
  };
  const lastUser = items.map((i) => i.kind).lastIndexOf("user");
  const answering = working ? Math.max(0, items.findLastIndex((it) => it.kind === "user" && (it.at ?? 0) <= (startedAt ?? Infinity))) : items.length;
  const turnReplies = replies(items.slice(0, answering));
  // A message sent to the agents meanwhile comes after them.
  const teamAt = working ? items.findLastIndex((it) => it.kind === "team" && it.endedAt === null) : -1;
  const team = items[teamAt]?.kind === "team" ? items[teamAt] : null;
  const askedAt = items.slice(0, Math.max(0, teamAt)).findLastIndex((it) => it.kind === "user");
  // A reopened chat says when it was, and when today's part of it starts.
  const sentAt = (from: number) => {
    const user = items.slice(from).find((i) => i.kind === "user");
    return user?.kind === "user" ? (user.at ?? null) : null;
  };
  const lines = new Map<number, number>();
  if (pastCount !== null) {
    const first = sentAt(0);
    if (first !== null) lines.set(0, first);
    const later = sentAt(pastCount);
    if (later !== null) lines.set(pastCount, later);
  }
  return (
    <div className="relative flex min-h-0 flex-1 flex-col">
      {team && <TeamTabs team={team} />}
      <div
        ref={scroller}
        onScroll={(e) => {
          if (!hasLatest) return;
          const el = e.currentTarget;
          pinned.current = el.scrollHeight - el.scrollTop - el.clientHeight < 24;
          setScrolledUp(!pinned.current);
        }}
        className="flex min-h-0 flex-1 flex-col gap-3.5 overflow-y-auto px-4 pt-4 pb-2 text-[13px]"
      >
        {items.length === 0 ? <Empty /> : <div className="mt-auto" />}
        {items.map((item, i) => {
          // While agents work, the open one's work comes first: what the first one made for all is one row.
          if (team && i > askedAt && i < teamAt) return i === askedAt + 1 ? <SharedPart key={i} items={items.slice(i, teamAt)} /> : null;
          // A version in the project says what the whole message changed.
          if (item.kind === "run" && item.runId && items.some((it) => it.kind === "looks" && it.used?.runId === item.runId && !it.used.undone)) return null;
          return (
          <Fragment key={i}>
            {lines.has(i) && (
              <Separator>
                <span className="tabular">{dayAndTime(lines.get(i)!)}</span>
              </Separator>
            )}
            {item === team ? <MemberView team={team} /> : <Item item={item} last={i === items.length - 1} past={pastCount !== null && i < pastCount} collapsed={item.kind === "steps" && (i < lastUser || (!working && items.slice(i + 1).some((x) => x.kind === "agent" || x.kind === "team")))} />}
            {turnReplies.has(i) && <CopyButton text={turnReplies.get(i)!} label="Copy reply" shown className="-mt-2.5 -ml-1" />}
          </Fragment>
          );
        })}
        {project && <ModelsQuestion kind="vision" />}
        {project && <ModelsQuestion kind="scene" />}
        {project && <ModelsQuestion kind="separation" />}
        {project && <ModelsQuestion kind="enhance" />}
        {project && <ModelsQuestion kind="object" />}
        {project && <ModelsQuestion kind="voice" />}
      </div>
      {scrolledUp && (
        <button
          type="button"
          aria-label="Go to the latest message"
          title="Go to the latest message"
          onClick={toLatest}
          className="absolute bottom-2 left-1/2 flex h-7 w-7 -translate-x-1/2 items-center justify-center rounded-full bg-raised text-fg shadow-[inset_0_0_0_1px_rgb(255_255_255/.1),0_4px_12px_rgb(0_0_0/.4)] transition-colors duration-[120ms] hover:bg-[#35353a]"
        >
          <ArrowDown size={15} />
        </button>
      )}
    </div>
  );
}

function Working() {
  const stopping = useAgent((s) => s.status === "stopping");
  return (
    <span role="status" className="tabular flex shrink-0 items-center gap-1.5 pr-2 text-[12px] font-medium text-tertiary">
      <Loader2 size={13} className="animate-spin" />
      {stopping ? "Stopping…" : <>Working · <Elapsed /></>}
    </span>
  );
}

function Chip({ icon, children, onRemove, label }: { icon: ReactNode; children: ReactNode; onRemove: () => void; label: string }) {
  return (
    <span className="flex h-[22px] min-w-0 items-center gap-[5px] rounded-md bg-white/[.08] pl-[7px] text-[12px] font-medium whitespace-nowrap text-secondary [&>svg]:shrink-0 [&>svg]:text-muted">
      {icon}
      {children}
      <button
        type="button"
        aria-label={`Don't send ${label}`}
        title={`Don't send ${label}`}
        onClick={(e) => {
          e.stopPropagation();
          onRemove();
        }}
        className="flex h-[22px] w-[17px] shrink-0 items-center rounded-r-md text-tertiary hover:text-fg"
      >
        <X size={11} />
      </button>
    </span>
  );
}

export function Elapsed() {
  // The start lives in the store, so moving the panel during a run does not restart the count.
  return <ElapsedSince start={useAgent((s) => s.startedAt)} />;
}

/** Pasting holds the whole file in memory on its way; + reads a larger one from its place instead. */
const MAX_PASTE_BYTES = 100 * 1024 * 1024;

async function pickAttachments() {
  const picked = await pickFiles({ multiple: true, filters: [{ name: "Pictures and videos", extensions: [...IMAGE_EXTENSIONS, ...VIDEO_EXTENSIONS] }] });
  if (picked) await attach(Array.isArray(picked) ? picked : [picked]);
}

/** Over the chat while files are dragged over it: that it takes them, or why it does not. */
function FileDrop() {
  const drop = useAgent((s) => s.fileDrop);
  const agent = useAgent((s) => s.agent);
  if (!drop) return null;
  const refused = !seesPictures(agent) ? `${agentName(agent)} can't see pictures here` : drop.taken === 0 ? "The chat takes pictures and videos" : null;
  return (
    <div
      data-testid="chat-drop"
      className={`pointer-events-none absolute inset-1.5 z-20 flex items-center justify-center rounded-[10px] border-2 ${refused ? "border-danger bg-danger/15" : "border-accent bg-accent/15"}`}
    >
      <span className="rounded-md bg-bg px-2 py-1 text-[12px] leading-tight font-semibold text-white">
        {refused ?? (drop.taken === 1 ? "Attach to your message" : `Attach ${drop.taken} files to your message`)}
      </span>
    </div>
  );
}

/** An agent outside the panel, such as one in a terminal, is editing: the panel waits, and Stop in the timeline stops it. */
function OtherRun({ label }: { label: string }) {
  return (
    <div role="status" className="mb-2 grid grid-cols-[20px_1fr] gap-2 rounded-[10px] bg-raised p-3 text-[12px] leading-[18px] text-fg/85">
      <Info size={16} className="text-accent" />
      <div>
        <div className="text-[13px] font-semibold text-fg">Another agent is editing.</div>
        {label}. Wait until it finishes, or stop it with Stop in the timeline.
      </div>
    </div>
  );
}

function Composer() {
  const about = useContext(About);
  const draft = useAgent((s) => s.draft);
  const attachments = useAgent((s) => s.attachments);
  const attaching = useAgent((s) => s.attaching);
  const status = useAgent((s) => s.status);
  const frame = useAgent((s) => s.frame);
  const thumbnail = useAgent((s) => s.thumbnail && about === "project");
  const template = useEditor((s) => (about === "project" ? (s.snap?.project.template ?? null) : null));
  const lockWhy = useLockWhy();
  const models = useCover((s) => s.models);
  const modelsJob = useEditor((s) => {
    const id = useCover.getState().modelsJob;
    return id && s.jobs[id]?.status === "running" ? s.jobs[id] : null;
  });
  const dropSelection = useAgent((s) => s.dropSelection);
  const dropPlayhead = useAgent((s) => s.dropPlayhead);
  const jobs = useAgent((s) => s.jobs);
  const running = jobs.filter((j) => j.status === "running");
  const failed = jobs.find((j) => j.status === "failed");
  const agents = useAgent((s) => s.agents);
  const agent = useAgent((s) => s.agent);
  const hasItems = useAgent((s) => s.items.length > 0);
  const reopened = useAgent((s) => s.pastCount !== null) && about === "project";
  const selected = useEditor((s) => s.selection.length);
  // From the selection and the project only, so playing does not recompute it every frame.
  const selection = useEditor((s) => s.selection);
  const project = useEditor((s) => s.snap?.project);
  const range = useMemo(() => {
    const chosen = new Set(selection);
    const clips = project?.tracks.flatMap((t) => t.clips).filter((c) => chosen.has(c.id)) ?? [];
    if (!clips.length) return null;
    if (clips.length === 1) return { one: clipName(clips[0], project!) };
    const start = clips.reduce((m, c) => Math.min(m, c.startUs), Infinity);
    const end = clips.reduce((m, c) => Math.max(m, c.startUs + c.durationUs), 0);
    return { range: `${formatTime(start, false)}–${formatTime(end, false)}` };
  }, [selection, project]);
  const playhead = useEditor((s) => formatTime(s.timeUs, !s.playing));
  const otherRun = useEditor((s) => (s.aiRun && status === "idle" ? s.aiRun : null));
  const asking = useEditor((s) => about === "project" && (!!s.visionModelQuestion || !!s.sceneModelQuestion || !!s.separationModelQuestion || !!s.enhanceModelQuestion || !!s.objectModelQuestion || !!s.voiceModelQuestion));
  const field = useRef<HTMLTextAreaElement>(null);
  const name = agentName(agent, agents);
  const pictures = seesPictures(agent);
  const plan = useChatGpt((s) => agent === "chatgpt" && planReady(s.status));
  const installed = agent !== "chatgpt" && !!agents?.find((a) => a.id === agent)?.path;
  const working = status !== "idle";
  const several = useAgent((s) => {
    const team = s.status === "idle" ? undefined : s.items.findLast((it) => it.kind === "team" && it.endedAt === null);
    return team?.kind === "team" ? team.members.length : 0;
  });
  const blocked = working ? steerBlocked() : sendBlocked();

  useLayoutEffect(() => {
    const el = field.current;
    if (!el) return;
    el.style.height = "auto";
    el.style.height = `${Math.min(el.scrollHeight, 160)}px`;
  }, [draft]);
  // The field takes focus when the panel opens, so typing can start at once.
  useEffect(() => field.current?.focus(), []);
  // And once files are added, so what to do with them can be typed at once.
  const adding = attaching > 0;
  useEffect(() => {
    if (adding) field.current?.focus();
  }, [adding]);

  // Enter that cannot send says why for a moment, instead of doing nothing.
  const [why, setWhy] = useState<string | null>(null);
  useEffect(() => {
    if (!why) return;
    const id = window.setTimeout(() => setWhy(null), 3000);
    return () => window.clearTimeout(id);
  }, [why]);
  // A new state makes an old reason wrong.
  useEffect(() => setWhy(null), [status]);
  // Fresh from the store: Enter can come before React has drawn the latest text.
  const submit = () => {
    const now = useAgent.getState();
    if (!now.draft.trim() && !now.thumbnail && !now.attachments.length) return;
    const reason = now.attaching ? "Wait until the attachment is added" : now.status === "idle" ? sendBlocked() : steerBlocked();
    if (reason) setWhy(reason);
    else if (useAgent.getState().status === "idle") void send(undefined, about);
    else void steer();
  };
  const sendTitle = !working
    ? "Send (Enter)"
    : agent === "codex" || agent === "opencode"
      ? `Send now (Enter). ${name} stops its current step and goes on with this, or answers it next when it has not started yet`
      : `Send now (Enter). ${name} takes it after its current step`;
  const sendButton = (
    <button
      type="button"
      aria-label={working ? "Send now" : "Send"}
      title={blocked ?? (draft.trim() || attachments.length || (thumbnail && !working) ? sendTitle : "Type a message first")}
      aria-disabled={!!blocked || (!draft.trim() && !thumbnail && !attachments.length) || undefined}
      onClick={submit}
      className="flex h-7 w-7 shrink-0 items-center justify-center rounded-full bg-accent-strong text-white transition-colors duration-[120ms] hover:bg-[#0064c8] aria-disabled:cursor-not-allowed aria-disabled:bg-white/[.08] aria-disabled:text-tertiary"
    >
      <ArrowUp size={15} />
    </button>
  );

  return (
    <div className="shrink-0 px-3 pt-1 pb-3">
      {otherRun && <OtherRun label={otherRun} />}
      {plan && (
        <div className="mb-1.5 flex items-center gap-1.5 px-1 text-[12px] text-muted">
          <ChatGptLogo size={12} className="shrink-0" />
          Using ChatGPT plan
          <span aria-hidden>·</span>
          <button type="button" title="Review and limit what Nuzky uses, in ChatGPT's settings" onClick={() => openWebPage("chatGptUsage")} className="text-accent hover:underline">
            Manage usage
          </button>
        </div>
      )}
      {/* A click on the model menu or its button keeps the focus there, which the menu needs to stay open. */}
      <div data-spot="ai-field" onClick={(e) => !(e.target as Element).closest("[role=menu],[aria-haspopup=menu]") && field.current?.focus()} className="flex flex-col gap-2.5 rounded-xl border border-white/[.08] bg-white/[.055] pt-2.5 pr-2.5 pb-2 pl-3">
        {about === "style" && (
          <div className="flex flex-wrap gap-1.5">
            <span className="flex h-[22px] items-center gap-1.5 rounded-md bg-white/[.08] px-2 text-[12px] text-fg" title="Messages here are about your style, for all your videos">
              <Scissors size={12} className="text-muted" />
              Your style
            </span>
          </div>
        )}
        {(attachments.length > 0 || attaching > 0 || (about === "project" && ((selected > 0 && !dropSelection) || !dropPlayhead || frame || thumbnail || template))) && (
          <div className="flex max-h-[76px] flex-wrap gap-1.5 overflow-y-auto">
            {attachments.map((a) => (
              <Chip
                key={a.path}
                icon={a.preview ? <img src={a.preview} alt="" className="h-4 w-4 shrink-0 rounded-[3px] object-cover" /> : a.kind === "video" ? <Film size={12} /> : <ImageIcon size={12} />}
                label={a.name}
                onRemove={() => detach(a.path)}
              >
                <span className="max-w-[160px] truncate" title={a.name}>
                  {a.name}
                </span>
              </Chip>
            ))}
            {attaching > 0 && (
              <span className="flex h-[22px] items-center gap-1.5 rounded-md bg-white/[.08] px-2 text-[12px] text-muted" role="status">
                <Loader2 size={12} className="animate-spin" />
                Adding…
              </span>
            )}
            {template && (
              <span
                className="flex h-[22px] min-w-0 items-center gap-1.5 whitespace-nowrap rounded-md bg-white/[.08] pl-1.5 text-[12px] text-fg/90 [&>svg]:text-muted"
                title={`The AI follows ${template.name} here: ${template.summaries.join("; ")}`}
              >
                <Clapperboard size={12} />
                <span className="max-w-[160px] truncate">Like {template.name}</span>
                <button
                  type="button"
                  aria-label={`Stop cutting like ${template.name} in this project`}
                  title={`Stop cutting like ${template.name} in this project`}
                  onClick={(e) => {
                    e.stopPropagation();
                    void stopUsing();
                  }}
                  {...lockedProps(lockWhy)}
                  className="flex h-[22px] w-5 items-center justify-center rounded-r-md text-muted hover:bg-white/[.08] hover:text-fg aria-disabled:cursor-not-allowed aria-disabled:opacity-40"
                >
                  <X size={11} />
                </button>
              </span>
            )}
            {about === "project" && thumbnail && (
              <Chip icon={<ImageIcon size={12} />} label="Make a thumbnail" onRemove={() => useAgent.setState({ thumbnail: false })}>
                Make a thumbnail
              </Chip>
            )}
            {about === "project" && selected > 0 && !dropSelection && (
              <Chip icon={<Film size={11} />} label="the selected clips" onRemove={() => useAgent.setState({ dropSelection: true })}>
                {range && "one" in range ? (
                  <span className="max-w-[160px] truncate" title={range.one}>
                    {range.one}
                  </span>
                ) : (
                  <>
                    {`${selected} clips`}
                    {range && <span className="tabular text-tertiary">· {range.range}</span>}
                  </>
                )}
              </Chip>
            )}
            {about !== "project" ? null : frame && pictures ? (
              <Chip icon={<ImageIcon size={11} />} label="the frame" onRemove={() => useAgent.setState({ frame: false })}>
                <span className="tabular">Frame {playhead}</span>
              </Chip>
            ) : (
              !dropPlayhead && (
                <Chip icon={<LocateFixed size={11} />} label="the playhead" onRemove={() => useAgent.setState({ dropPlayhead: true, frame: false })}>
                  <span className="tabular">{playhead}</span>
                </Chip>
              )
            )}
          </div>
        )}
        {!working && thumbnail && models && !models.downloaded && !models.unavailable && (
          <div className="flex items-center gap-2 text-[12px] text-fg/85" role="status">
            {modelsJob ? (
              <>
                <Loader2 size={13} className="shrink-0 animate-spin text-accent" />
                <span className="tabular min-w-0 flex-1 truncate">Downloading cover models {Math.round(modelsJob.progress * 100)}%</span>
                <Button className="h-6 px-2 text-[12px]" onClick={() => void api.cancelJob(modelsJob.id)}>
                  Stop
                </Button>
              </>
            ) : (
              <>
                <span className="min-w-0 flex-1">Needs the cover models first ({models.sizeMb} MB, once).</span>
                <Button className="h-6 px-2 text-[12px]" onClick={() => void downloadModels()}>
                  Download
                </Button>
              </>
            )}
          </div>
        )}
        {!working && running.length > 0 ? (
          <div className="flex items-center gap-2 text-[12px] text-fg/85" role="status">
            <Loader2 size={13} className="shrink-0 animate-spin text-accent" />
            <span className="tabular min-w-0 flex-1 truncate">
              {jobText(running[0])}
              {running.length > 1 && <span className="text-muted"> · {running.length - 1} more</span>}
            </span>
            <Button className="h-6 px-2 text-[12px]" disabled={running.every((j) => j.cancel_requested)} title="Stop what the agent started. It can start it again when you ask." onClick={() => void stop()}>
              Stop
            </Button>
          </div>
        ) : (
          !working &&
          failed && (
            <div className="flex items-center gap-2 text-[12px] text-fg/85" role="status">
              <AlertCircle size={13} className="shrink-0 text-danger" />
              <span className="min-w-0 flex-1 truncate" title={jobText(failed)}>
                {jobText(failed)}
              </span>
            </div>
          )
        )}
        <textarea
          ref={field}
          rows={1}
          value={draft}
          aria-label={`Message to ${name}`}
          placeholder={several ? `Tell all ${several} agents more…` : working ? `Tell ${name} more while it works…` : blocked === "Start a new chat to send this" ? `${name} can't continue this chat` : reopened ? `Continue with ${name}` : agent === "chatgpt" && !plan ? "Sign in to ChatGPT to start" : thumbnail ? "Add a note, e.g. the hook (optional)" : about === "style" ? "What should change in how you edit?" : hasItems ? "Ask for another change…" : `Ask ${name} to edit…`}
          onChange={(e) => useAgent.setState({ draft: e.target.value })}
          onPaste={(e) => {
            // A screenshot, or a file copied in Finder; text pastes as usual.
            // WebKit names every pasted screenshot image.png; the time tells them apart.
            const files = [...e.clipboardData.files]
              .filter((f) => !f.type || /^(image|video)\//.test(f.type))
              .map((f) => (f.name === "image.png" ? new File([f], `Pasted ${new Date().toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", second: "2-digit" })}.png`, { type: f.type }) : f));
            if (!files.length) return;
            e.preventDefault();
            const big = files.find((f) => f.size > MAX_PASTE_BYTES);
            if (big) useEditor.getState().toast({ kind: "error", text: `${big.name} is too big to paste. Attach it with + instead.` });
            void attach(files.filter((f) => f.size <= MAX_PASTE_BYTES));
          }}
          onKeyDown={(e) => {
            if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
              e.preventDefault();
              submit();
            }
          }}
          className="block max-h-40 w-full resize-none bg-transparent text-[13px] leading-[19px] text-fg outline-none placeholder:text-faint"
        />
        <div className="relative flex items-center gap-0.5">
          <IconButton
              label={pictures ? "Attach pictures or videos. You can also drop them on the chat or paste them." : `${name} can't see pictures here`}
              disabled={!pictures}
              onClick={() => void pickAttachments()}
              className="h-7 w-7"
              quiet
            >
              <Plus size={15} />
            </IconButton>
          {about === "project" && (
          <IconButton
            label={!pictures ? `${name} can't see the frame here` : frame ? "Don't show the agent the frame at the playhead" : "Show the agent the frame at the playhead"}
            disabled={!pictures}
            active={frame && pictures}
            onClick={() => useAgent.setState(frame ? { frame: false } : { frame: true, dropPlayhead: false })}
            className={frame && pictures ? "h-7 w-auto gap-1.5 px-2 text-[12px] font-medium" : "h-7 w-7"}
            quiet
          >
            <ImageIcon size={15} />
            {frame && pictures && "Frame"}
          </IconButton>
          )}
          {(plan || installed) && !working && <ModelMenu />}
          {(plan || installed) && !working && about === "project" && <TeamMenu />}
          <span className="flex-1" />
          {why ? (
            <span className="min-w-0 truncate pr-2 text-[12px] text-fg/85" role="status">
              {why}
            </span>
          ) : (
            working && !asking && <Working />
          )}
          {working ? (
            <>
              <Button
                variant="plain"
                pill
                className="h-7 gap-1.5 bg-white/[.09]! px-[11px]! text-[12px] font-semibold hover:bg-white/[.14]! aria-disabled:hover:bg-white/[.09]!"
                disabled={status === "stopping"}
                title={several ? "Stop all agents. What they did so far stays, and Undo takes it back." : "Stop the agent. What it did so far stays, and Undo takes it back."}
                onClick={() => void stop()}
              >
                <Square size={10} strokeWidth={2.5} /> {several ? "Stop all" : "Stop"}
              </Button>
              {(draft.trim() || attachments.length > 0) && sendButton}
            </>
          ) : (
            sendButton
          )}
        </div>
      </div>
    </div>
  );
}

/** The agent, model and effort the panel sends with: one button, and a menu with the agents beside their models, over the effort. */
function ModelMenu() {
  const agent = useAgent((s) => s.agent);
  const models = useModels();
  const error = models.errors[agent];
  const { model, effort, efforts } = resolved(agent, models);
  // Without a model Claude Code, OpenCode and Gemini use their own setting, and so does Codex when its list didn't load.
  const name = model?.displayName ?? (ownDefault(agent) || (agent === "codex" && error) ? "Default" : error ? "No models" : "Loading models…");
  return (
    <Menu
      label="Model"
      up
      width="max-w-[344px]"
      place="-inset-x-2"
      row
      shrink
      trigger={({ open, toggle, ref }) => (
        <button
          ref={ref}
          type="button"
          aria-haspopup="menu"
          aria-expanded={open}
          aria-label={`Model: ${name}${effort ? `, effort: ${effortLabel(effort)}` : ""}`}
          title="Choose the agent, model and effort"
          onClick={toggle}
          className={`flex h-7 min-w-0 max-w-full items-center gap-1.5 rounded-lg px-2 text-[12px] text-secondary hover:bg-white/[.08] ${open ? "bg-white/[.08]" : ""}`}
        >
          <span className="truncate">{name}</span>
          {effort && (
            <>
              <span aria-hidden className="size-[3px] shrink-0 rounded-full bg-subtle" />
              <span className="shrink-0">{EFFORTS[effort]?.short ?? effortLabel(effort)}</span>
            </>
          )}
          <ChevronDown size={13} className="shrink-0 text-tertiary" />
        </button>
      )}
    >
      {() => (
        <div className="flex h-[284px] min-h-[184px] shrink flex-col">
          <div className="flex min-h-0 flex-1">
            <AgentRail />
            <div className="my-1 w-px shrink-0 bg-white/[.08]" />
            <ModelList key={agent} />
          </div>
          {efforts.length > 0 && (
            <div className="shrink-0 px-1 pb-1">
              <div className="my-1 h-px bg-white/[.08]" />
              <div className="flex items-baseline gap-3 px-1 pb-1.5 pt-1 text-[12px] leading-[16px]">
                <span className="font-medium text-fg">Effort</span>
                <span className="ml-auto min-w-0 truncate text-muted" aria-live="polite">
                  {effort ? (EFFORTS[effort]?.hint ?? `${effortLabel(effort)} effort.`) : "Uses your Claude Code setting."}
                </span>
              </div>
              <Segmented
                compact
                label="Effort"
                value={effort}
                options={efforts.map((e) => ({ id: e, label: EFFORTS[e]?.short ?? effortLabel(e), title: effortLabel(e) }))}
                onChange={(e) => chooseEffort(agent, e)}
              />
            </div>
          )}
        </div>
      )}
    </Menu>
  );
}

const CHOSEN_MODEL = "[role=menuitemradio][aria-checked=true]";

/** The agents of the model menu, one Tab stop: ↑/↓ move between them, → goes to the models. */
function AgentRail() {
  const agents = useAgent((s) => s.agents);
  const agent = useAgent((s) => s.agent);
  const left = useAgent((s) => s.jobs.some((j) => j.status === "running"));
  const signedIn = useChatGpt((s) => planReady(s.status));
  const ready: AgentId[] = [...(agents ?? []).filter((a) => a.path).map((a) => a.id), "chatgpt"];
  const onKey = (e: KeyboardEvent<HTMLDivElement>) => {
    const rows = [...e.currentTarget.querySelectorAll<HTMLElement>("button")];
    const i = rows.indexOf(document.activeElement as HTMLElement);
    const menu = e.currentTarget.closest("[role=menu]");
    const to =
      e.key === "ArrowRight"
        ? (menu?.querySelector<HTMLElement>(CHOSEN_MODEL) ?? menu?.querySelector<HTMLElement>("[role^=menuitem]"))
        : { ArrowDown: rows[(i + 1) % rows.length], ArrowUp: rows[(i + rows.length - 1) % rows.length], Home: rows[0], End: rows[rows.length - 1] }[e.key];
    if (!to) return;
    e.preventDefault();
    e.stopPropagation();
    to.focus();
  };
  return (
    <div className="w-[92px] shrink-0 overflow-y-auto p-1">
      <div role="group" aria-label="Agent" className="relative flex flex-col" onKeyDown={onKey}>
        <SegThumb value={agent} className="rounded-lg" />
        {ready.map((id) => {
          const signIn = id === "chatgpt" && !signedIn;
          return (
            <button
              key={id}
              type="button"
              data-seg={id}
              aria-pressed={id === agent}
              tabIndex={id === agent ? 0 : -1}
              title={id === agent ? undefined : `${signIn ? "Opens signing in to ChatGPT and starts" : "Starts"} a new chat${left ? ", and stops what the agent is still doing" : ""}. Your message stays.`}
              onClick={(e) => {
                e.currentTarget.focus();
                pickAgent(id);
              }}
              className={`relative h-8 shrink-0 rounded-lg px-2 text-left text-[13px] whitespace-nowrap transition-colors duration-[120ms] ease-out ${id === agent ? "font-medium text-fg" : "text-fg/70 hover:text-fg"}`}
            >
              {id === "claude" ? "Claude" : agentName(id, agents)}
            </button>
          );
        })}
      </div>
    </div>
  );
}

/** OpenCode names a model `provider/model`; the other agents name no provider. */
const providerOf = (m?: AgentModel) => (m?.displayName.includes("/") ? m.displayName.slice(0, m.displayName.indexOf("/")) : "");

/** The chosen agent's models, under their provider when they name one. ← goes to the agents. */
function ModelList() {
  const agent = useAgent((s) => s.agent);
  const models = useModels();
  const list = models.lists[agent];
  const error = models.errors[agent];
  const { model } = resolved(agent, models);
  const scroller = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const box = scroller.current;
    const chosen = box?.querySelector<HTMLElement>(CHOSEN_MODEL);
    if (box && chosen) box.scrollTop = chosen.offsetTop - (box.clientHeight - chosen.offsetHeight) / 2;
  }, [list]);
  const onKey = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.key !== "ArrowLeft") return;
    e.preventDefault();
    e.stopPropagation();
    e.currentTarget.closest("[role=menu]")?.querySelector<HTMLElement>("[aria-label=Agent] [aria-pressed=true]")?.focus();
  };
  return (
    <div ref={scroller} onKeyDown={onKey} className="scroll-shown relative min-w-0 flex-1 scroll-py-1 overflow-y-auto p-1">
      {ownDefault(agent) && (
        <MenuItem checked={!model} onClick={() => chooseModel(agent, null)}>
          <span className="flex-1" title={ownDefaultLabel(agent)}>
            Default
          </span>
        </MenuItem>
      )}
      {error ? (
        <>
          <p className="flex gap-1.5 px-2 py-1.5 text-[12px] leading-[17px] text-fg/85">
            <AlertCircle size={13} className="mt-0.5 shrink-0 text-danger" />
            {error}
          </p>
          <MenuItem onClick={() => void loadModels(agent, agent === "chatgpt" ? models.chatgptFor : null)}>Try again</MenuItem>
        </>
      ) : !list ? (
        <p className="flex h-8 items-center gap-2 px-2 text-[12px] text-muted">
          <Loader2 size={14} className="shrink-0 animate-spin text-accent" />
          Loading models…
        </p>
      ) : (
        list.map((m, i) => (
          <Fragment key={m.slug}>
            {providerOf(m) !== providerOf(list[i - 1]) && <p className="truncate px-2 pb-1 pt-2 text-[12px] leading-[16px] text-muted">{providerOf(m)}</p>}
            <MenuItem checked={m.slug === model?.slug} onClick={() => chooseModel(agent, m.slug)}>
              <span className="truncate" title={m.displayName}>
                {m.displayName.slice(providerOf(m) ? providerOf(m).length + 1 : 0)}
              </span>
            </MenuItem>
          </Fragment>
        ))
      )}
    </div>
  );
}

/** The AI chat: header, conversation and the field to write in. AiDock places it. */
/** `about: "style"` is the panel beside the Your style page: it stays there, and messages are about the style. */
export function AiPanel({
  panelRef,
  className = "",
  about = "project",
  onClose,
  shared = false,
  fixed = false,
}: {
  panelRef: React.RefObject<HTMLElement | null>;
  className?: string;
  about?: AiAbout;
  onClose?: () => void;
  /** In the column it shares with the inspector, with the switch between them in place of the agent's name. */
  shared?: boolean;
  /** It stays where it is, as in the intro. */
  fixed?: boolean;
}) {
  const { withKey } = useKeyLabels();
  const busy = useAgent((s) => s.status !== "idle");
  const empty = useAgent((s) => s.items.length === 0);
  const left = useAgent((s) => s.jobs.some((j) => j.status === "running"));
  const kept = useAgent((s) => (s.chats === null ? null : s.chats.length));
  const projectName = useEditor((s) => s.snap?.project.name);
  const dropping = useAgent((s) => s.fileDrop !== null);
  const [listing, setListing] = useState(false);
  // An answer starting elsewhere, such as Make it with AI, brings the conversation back, and so do files dragged over the list.
  useEffect(() => {
    if (busy || dropping) setListing(false);
  }, [busy, dropping]);
  // Your style is about every project, so a project's reopened chat does not continue there.
  useEffect(() => {
    if (about === "style" && useAgent.getState().pastCount !== null) newChat();
  }, [about]);
  useEffect(() => {
    if (useAgent.getState().agents === null) void loadAgents();
  }, []);
  const movable = about === "project" && !fixed;
  const move = (e: React.PointerEvent) => panelRef.current && startMove(e, panelRef.current);
  return (
    <About value={about}>
    <aside
      ref={panelRef as React.RefObject<HTMLElement>}
      aria-label="AI"
      className={`pane flex flex-col overflow-hidden ${className}`}
    >
      <header
        // The header's empty space moves the panel too; its buttons keep their clicks.
        onPointerDown={(e) => movable && e.target === e.currentTarget && move(e)}
        className="flex h-12 shrink-0 items-center gap-0.5 border-b border-white/[.07] pr-2 pl-1"
      >
        {movable ? <PlaceMenu panel={panelRef} /> : fixed && <span className="w-1.5" />}
        {listing ? (
          <>
            <IconButton label="Back to the chat (Esc)" onClick={() => setListing(false)} className="h-7 w-7" quiet>
              <ArrowLeft size={15} />
            </IconButton>
            <h2 className="min-w-0 truncate px-1 text-[13px] font-semibold text-fg">Chats in {projectName ?? "this project"}</h2>
          </>
        ) : shared ? (
          <ColumnSwitch />
        ) : (
          <AgentMenu />
        )}
        <span className={`flex-1 self-stretch ${movable ? "cursor-grab" : ""}`} onPointerDown={movable ? move : undefined} />
        {about === "project" && !listing && (
          <IconButton
            label={busy ? "Past chats: wait for the answer, or stop it." : kept === null ? "Past chats: loading…" : kept === 0 ? "Past chats: none in this project yet." : "Past chats in this project"}
            disabled={busy || !kept}
            onClick={() => setListing(true)}
            className="h-7 w-7"
            quiet
          >
            <MessagesSquare size={15} />
          </IconButton>
        )}
        {!listing && (
        <IconButton
          label={busy ? "New chat: wait for the answer, or stop it." : empty ? "New chat: there is nothing to clear yet." : left ? "New chat: stops what the agent is still doing" : "New chat"}
          disabled={busy || empty}
          onClick={newChat}
          className="h-7 w-7"
          quiet
        >
          <SquarePen size={15} />
        </IconButton>
        )}
        <IconButton label={about === "style" ? "Close AI" : withKey("Close AI", "aiPanel")} onClick={onClose ?? (() => useDock.setState({ open: false }))} className="h-7 w-7" quiet>
          <X size={15} />
        </IconButton>
      </header>
      {listing ? (
        <ChatList onBack={() => setListing(false)} />
      ) : (
        <div className="relative flex min-h-0 flex-1 flex-col">
          <Conversation />
          <Composer />
          <FileDrop />
        </div>
      )}
    </aside>
    </About>
  );
}

/** The chats this project keeps, newest first: one opens to read and continue. ↑/↓, Home and End move, Enter opens, Esc goes back. */
function ChatList({ onBack }: { onBack: () => void }) {
  const chats = useAgent((s) => s.chats);
  const current = useAgent((s) => s.chat);
  const agents = useAgent((s) => s.agents);
  const left = useAgent((s) => s.jobs.some((j) => j.status === "running"));
  const list = useRef<HTMLUListElement>(null);
  const loaded = chats !== null;
  useEffect(() => void loadChats(), []);
  // Focus starts on the open chat, so Enter goes back to it and ↑/↓ reach the others.
  useEffect(() => {
    const rows = [...(list.current?.querySelectorAll<HTMLElement>("button") ?? [])];
    (rows.find((el) => el.dataset.current) ?? rows[0])?.focus();
  }, [loaded]);
  const onKey = (e: KeyboardEvent<HTMLDivElement>) => {
    const rows = [...(list.current?.querySelectorAll<HTMLElement>("button") ?? [])];
    const i = rows.indexOf(document.activeElement as HTMLElement);
    const next = { ArrowDown: i + 1, ArrowUp: i - 1, Home: 0, End: rows.length - 1 }[e.key];
    if (e.key !== "Escape" && next === undefined) return;
    // Only the list's own keys stay here; Ctrl+J and the editor's shortcuts still work.
    e.stopPropagation();
    e.preventDefault();
    if (e.key === "Escape") onBack();
    else rows[Math.max(0, Math.min(rows.length - 1, next!))]?.focus();
  };
  return (
    <div onKeyDown={onKey} className="flex min-h-0 flex-1 flex-col overflow-y-auto px-2 py-2 text-[13px]">
      {left && <p className="mb-1 px-2 text-[12px] leading-[17px] text-muted">Opening another chat stops what the agent is still doing.</p>}
      {chats === null ? (
        <p className="px-2 py-1.5 text-[12px] text-muted">Loading your chats…</p>
      ) : (
        <ul ref={list} aria-label="Past chats" className="flex flex-col gap-0.5">
          {chats.map((c) => {
            const open = c.id === current;
            return (
              <li key={c.id}>
                <button
                  type="button"
                  data-current={open || undefined}
                  aria-current={open || undefined}
                  onClick={() => (open ? onBack() : void openChat(c.id).then(onBack))}
                  className="flex w-full flex-col gap-0.5 rounded-lg px-2.5 py-2 text-left hover:bg-white/[.06]"
                >
                  <span className="flex w-full items-baseline gap-2">
                    <span className="min-w-0 truncate font-medium text-fg" title={c.title || undefined}>
                      {c.title || "Untitled chat"}
                    </span>
                    {open && <span className="shrink-0 text-[12px] text-accent">Open now</span>}
                  </span>
                  <span className="tabular text-[12px] text-muted">
                    {agentName(c.agent, agents)} · {dayAndTime(c.updatedMs)}
                  </span>
                </button>
              </li>
            );
          })}
        </ul>
      )}
    </div>
  );
}
