import { useState, type FocusEvent, type KeyboardEvent, type MouseEvent, type ReactNode } from "react";
import { AudioLines, Clock, Ellipsis, Flag, History, ImageOff, Loader2, Pause, Pencil, Play, Plus, RotateCcw, SwatchBook, Trash2, Type, Undo2, Upload } from "lucide-react";
import { api } from "../../lib/api";
import { fontCss } from "../../lib/fonts";
import { previewSound, stopPreview, useSounds } from "../../lib/sounds";
import { ON_THIS_COMPUTER } from "../../lib/system";
import { byWhom, change, creditOf, cutOf, durationOf, family, formatOf, isMusic, itemState, pixels, renameItem, replaceFile, replaceable, startFromTeamTemplate, teamBlocked, trashItem, useItemPicture, useTeamHome } from "../../lib/teamHome";
import { asAccount, useTeams } from "../../lib/teams";
import { formatLength } from "../../lib/time";
import type { CaptionPreset, TeamEntry, TeamView, TemplateInfo } from "../../lib/types";
import { BrandIcon, brandColor } from "../BrandIcons";
import { FadeImg, Menu, TextSwatch, gridKeys, type MenuEntry } from "../ui";
import { NameInput } from "./parts";

type At = { x: number; y: number; align?: "start" | "end" };

export const openItem = (id: string | null) => useTeams.setState({ item: id });

/** Plays a sound of the team, or stops it when it is the one playing. A song shared as a link plays once this computer has it. */
export function playItem(team: string, { item }: TeamEntry) {
  const id = item.kind === "youtube-song" ? `youtube:${String(item.meta.videoId)}` : `team:${item.id}`;
  if (useSounds.getState().preview?.id === id) return stopPreview();
  void previewSound(id, () => (item.kind === "youtube-song" ? api.soundPreview(id) : asAccount((account) => api.teamSoundPreview(account, team, item.id))));
}

const playing = ({ item }: TeamEntry) => (s: { preview: { id: string; loading: boolean } | null }) => (s.preview && (s.preview.id === `team:${item.id}` || s.preview.id === `youtube:${String(item.meta.videoId)}`) ? s.preview : null);

/** What can be done with an item, in the order of how often it is. */
function itemActions({ team, sync }: TeamView, entry: TeamEntry, template: TemplateInfo | undefined, back: HTMLElement): MenuEntry[] {
  const { item } = entry;
  const blocked = teamBlocked(sync);
  const away = entry.file === "coming" ? "It isn't downloaded yet." : entry.file === "unusable" ? "Nuzky can't use this file." : null;
  return [
    ...(template ? [{ label: "Start a video", icon: <Plus size={15} />, keys: "Enter", disabled: away, run: () => void startFromTeamTemplate(template) }] : []),
    ...(durationOf(entry) && !template ? [{ label: "Play", icon: <Play size={15} />, keys: "Space", disabled: item.kind === "sound" ? away : null, run: () => playItem(team.id, entry) }] : []),
    ...(entry.refused
      ? [
          { label: "Try to share it again", icon: <RotateCcw size={15} />, run: () => void change(team.id, (account) => api.teamRetry(account, team.id)) },
          { label: item.revision === 0 ? "Don't share it" : "Discard my change", icon: <Undo2 size={15} />, run: () => void change(team.id, (account) => api.teamDiscardChange(account, team.id, item.id)) },
          "separator" as const,
        ]
      : []),
    { label: "Details and earlier versions", icon: <History size={15} />, run: () => openItem(item.id) },
    { label: "Rename", icon: <Pencil size={15} />, keys: "F2", disabled: blocked, run: () => useTeamHome.setState({ renaming: item.id }) },
    ...(replaceable(entry) ? [{ label: "Replace file…", icon: <Upload size={15} />, disabled: blocked, run: () => void replaceFile(team.id, entry) }] : []),
    { label: "Report…", icon: <Flag size={15} />, disabled: item.revision === 0 ? "Only what is with the team can be reported." : null, run: () => useTeamHome.setState({ reporting: { team: team.id, item: item.id, name: item.name } }) },
    "separator",
    {
      label: "Move to Trash",
      icon: <Trash2 size={15} />,
      keys: "Delete",
      danger: true,
      disabled: blocked,
      run: () => {
        void trashItem(team.id, entry);
        focusBeside(back);
      },
    },
  ];
}

/** Focus stays in the list when an item leaves it: on the one after it, or before. */
function focusBeside(el: HTMLElement) {
  const all = [...(el.closest("[data-items]")?.querySelectorAll<HTMLElement>("[data-item]") ?? [])];
  const at = all.indexOf(el);
  (all[at + 1] ?? all[at - 1])?.focus();
}

/** A list or a grid of items with one Tab stop: arrows move, Enter opens, Space plays, F2 renames, Delete throws away. */
export function Items({ view, entries, templates, label, className = "", children, after }: { view: TeamView; entries: TeamEntry[]; templates?: TemplateInfo[]; label: string; className?: string; children: (entry: TeamEntry, props: ItemProps) => ReactNode; after?: ReactNode }) {
  const [focused, setFocused] = useState<string | null>(null);
  const [menu, setMenu] = useState<{ entry: TeamEntry; at: At; keyboard: boolean; back: HTMLElement } | null>(null);
  const open = useTeams((s) => s.item);
  const team = view.team.id;
  const stop = entries.some(({ item }) => item.id === focused) ? focused : entries[0]?.item.id;
  const templateOf = (entry: TeamEntry) => templates?.find((t) => t.id === `team:${entry.item.id}`);
  const props = (entry: TeamEntry): ItemProps => {
    const { id } = entry.item;
    const template = templateOf(entry);
    const run = () => (template ? void startFromTeamTemplate(template) : openItem(open === id ? null : id));
    return {
      "data-item": id,
      tabIndex: id === stop ? 0 : -1,
      "aria-current": open === id || undefined,
      onFocus: () => setFocused(id),
      onClick: (e) => !(e.target as Element).closest("button, input") && run(),
      onContextMenu: (e) => {
        e.preventDefault();
        setMenu({ entry, at: { x: e.clientX, y: e.clientY }, keyboard: false, back: e.currentTarget });
      },
      onKeyDown: (e) => {
        if (e.target !== e.currentTarget) return;
        const act = () => {
          e.preventDefault();
          e.stopPropagation();
        };
        if (e.key === "Enter") {
          act();
          run();
        } else if (e.key === " ") {
          act();
          if (durationOf(entry) && !template) playItem(team, entry);
          else run();
        } else if (e.key === "F2" && !teamBlocked(view.sync)) {
          act();
          useTeamHome.setState({ renaming: id });
        } else if ((e.key === "Delete" || e.key === "Backspace") && !teamBlocked(view.sync)) {
          act();
          focusBeside(e.currentTarget);
          void trashItem(team, entry);
        } else if (e.key === "ContextMenu" || (e.shiftKey && e.key === "F10")) {
          act();
          const r = e.currentTarget.getBoundingClientRect();
          setMenu({ entry, at: { x: r.left + 12, y: r.top + 24 }, keyboard: true, back: e.currentTarget });
        }
      },
      more: (
        <button
          type="button"
          tabIndex={-1}
          aria-hidden
          title="More"
          onClick={(e) => {
            const r = e.currentTarget.getBoundingClientRect();
            const back = e.currentTarget.closest<HTMLElement>("[data-item]") ?? e.currentTarget;
            setMenu({ entry, at: { x: r.right, y: r.bottom + 4, align: "end" }, keyboard: false, back });
          }}
          className={`flex h-6 w-6 shrink-0 items-center justify-center rounded-full transition-colors duration-[120ms] ease-out hover:bg-white/[.08] hover:text-fg ${menu?.entry.item.id === id ? "bg-white/[.08] text-fg" : "text-muted"}`}
        >
          <Ellipsis size={16} />
        </button>
      ),
      marked: open === id || menu?.entry.item.id === id,
      template,
    };
  };
  return (
    <>
      <div role="group" aria-label={label} data-items onKeyDown={gridKeys("[data-item]")} className={className}>
        {entries.map((entry) => children(entry, props(entry)))}
        {after}
      </div>
      {menu && (
        <Menu
          items={itemActions(view, menu.entry, templateOf(menu.entry), menu.back)}
          at={menu.at}
          label={menu.entry.item.name}
          keyboard={menu.keyboard}
          onClose={(chose) => {
            const { back } = menu;
            setMenu(null);
            if (!chose) back.focus();
          }}
        />
      )}
    </>
  );
}

export type ItemProps = {
  "data-item": string;
  tabIndex: number;
  "aria-current": true | undefined;
  onFocus: (e: FocusEvent) => void;
  onClick: (e: MouseEvent<HTMLElement>) => void;
  onContextMenu: (e: MouseEvent<HTMLElement>) => void;
  onKeyDown: (e: KeyboardEvent<HTMLElement>) => void;
  /** The ⋯ button that opens its menu. */
  more: ReactNode;
  /** Its details or its menu are open. */
  marked: boolean;
  template: TemplateInfo | undefined;
};

/** Its name, or the field to rename it. */
export function ItemName({ view, entry, className = "" }: { view: TeamView; entry: TeamEntry; className?: string }) {
  const renaming = useTeamHome((s) => s.renaming === entry.item.id);
  if (!renaming)
    return (
      <span data-name className={`truncate text-fg ${className}`} title={entry.item.name}>
        {entry.item.name}
      </span>
    );
  return (
    <NameInput
      initial={entry.item.name}
      label="Name"
      onDone={(name) => {
        void (name === null ? useTeamHome.setState({ renaming: null }) : renameItem(view.team.id, entry, name));
        requestAnimationFrame(() => document.querySelector<HTMLElement>(`[data-item="${entry.item.id}"]`)?.focus());
      }}
    />
  );
}

/** Under the name: what holds it up, or else `children`. */
function State({ view, entry, children }: { view: TeamView; entry: TeamEntry; children?: ReactNode }) {
  const state = itemState(entry, view.sync, ON_THIS_COMPUTER);
  if (!state) return children;
  return (
    <span className={`truncate ${state.bad ? "text-warn" : ""}`} title={state.text}>
      {state.text}
    </span>
  );
}

const frame = (marked: boolean) =>
  `relative isolate w-full overflow-hidden rounded-[10px] bg-raised outline-2 outline-offset-2 transition-[outline-color] duration-[120ms] ease-out after:pointer-events-none after:absolute after:inset-0 after:z-[2] after:rounded-[10px] after:shadow-[inset_0_0_0_1px_rgb(255_255_255/.07)] group-hover/item:after:shadow-[inset_0_0_0_1px_rgb(255_255_255/.35)] ${marked ? "outline-accent" : "outline-transparent group-focus-visible/item:outline-accent"}`;

const FULL = /^(JPG|HEIC|HEIF)$/;

/** An image as it is, a photo filling its box; what is not here yet or can't be drawn says so with an icon. */
export function ItemPicture({ entry }: { entry: TeamEntry }) {
  const url = useItemPicture(entry);
  if (url) return <FadeImg src={url} alt="" draggable={false} className={`absolute inset-0 h-full w-full ${entry.item.kind === "lut" || FULL.test(formatOf(entry)) ? "object-cover" : "object-contain"}`} />;
  const Icon = entry.file === "coming" ? Loader2 : url === null || entry.file === "unusable" ? ImageOff : null;
  return <span className="absolute inset-0 flex items-center justify-center text-muted">{Icon && <Icon size={18} className={entry.file === "coming" ? "animate-spin" : ""} />}</span>;
}

const TILE = "group/item flex min-w-0 cursor-default flex-col outline-none";

export function ImageTile({ view, entry, props: { more, marked, template: _, ...props }, details = true }: { view: TeamView; entry: TeamEntry; props: ItemProps; details?: boolean }) {
  return (
    <div role="button" aria-label={`${entry.item.name}, image`} {...props} className={TILE}>
      <div className={`${frame(marked)} aspect-square`}>
        <ItemPicture entry={entry} />
      </div>
      <div className="mt-2 flex min-w-0 items-start gap-1">
        <div className="flex min-w-0 flex-1 flex-col gap-0.5 text-[12px] leading-[15px] text-muted">
          <ItemName view={view} entry={entry} className="font-medium" />
          <State view={view} entry={entry}>
            {details && <span className="tabular truncate">{[formatOf(entry), pixels(entry)].filter(Boolean).join(" · ")}</span>}
          </State>
        </div>
        {details && <span className="-mt-1 -mr-1 opacity-0 group-focus-within/item:opacity-100 group-hover/item:opacity-100 has-[.text-fg]:opacity-100">{more}</span>}
      </div>
    </div>
  );
}

const ROW = "group/item flex min-h-[52px] cursor-default items-center gap-2.5 rounded-xl px-1.5 py-1.5 outline-none hover:bg-white/[.05] focus-visible:outline-2 focus-visible:outline-accent";

export function SoundRow({ view, entry, props: { more, marked, template: _, ...props } }: { view: TeamView; entry: TeamEntry; props: ItemProps }) {
  const preview = useSounds(playing(entry));
  const { item } = entry;
  const link = item.kind === "youtube-song";
  const here = link || entry.file === "here";
  return (
    <div role="button" aria-label={`${item.name}, ${link ? "song from YouTube" : isMusic(entry) ? "music" : "sound"}, ${formatLength(durationOf(entry))}`} {...props} className={`${ROW} ${marked ? "bg-white/[.08]" : ""}`}>
      <button
        type="button"
        tabIndex={-1}
        aria-hidden
        title={here ? (preview ? "Stop" : "Play") : "It isn't downloaded yet"}
        aria-disabled={!here || undefined}
        onClick={here ? () => playItem(view.team.id, entry) : undefined}
        className={`flex h-10 w-10 shrink-0 items-center justify-center rounded-md ${entry.refused ? "bg-warn/20 text-warn" : `text-fg ${isMusic(entry) ? "bg-clip-audio" : "bg-white/[.07]"}`} ${here ? "" : "opacity-50"}`}
      >
        {preview?.loading ? (
          <Loader2 size={16} className="animate-spin" />
        ) : preview ? (
          <Pause size={16} fill="currentColor" />
        ) : entry.refused ? (
          <Clock size={18} />
        ) : (
          <>
            <AudioLines size={18} className={here ? "group-hover/item:hidden group-focus-visible/item:hidden" : ""} />
            {here && <Play size={16} fill="currentColor" className="hidden group-hover/item:block group-focus-visible/item:block" />}
          </>
        )}
      </button>
      <div className="flex min-w-0 flex-1 flex-col gap-0.5 text-[12px] text-muted">
        <ItemName view={view} entry={entry} className="text-[13px]" />
        <State view={view} entry={entry}>
          {link ? (
            <span className="flex min-w-0 items-center gap-1.5">
              <BrandIcon brand="youtube" size={14} color={brandColor("youtube")} />
              <span className="truncate">From YouTube, shared as a link</span>
            </span>
          ) : (
            <span className="truncate">{creditOf(entry) ?? byWhom(entry)}</span>
          )}
        </State>
      </div>
      {entry.refused && item.revision === 0 && (
        <button type="button" onClick={() => void change(view.team.id, (account) => api.teamDiscardChange(account, view.team.id, item.id))} className="btn btn-pill h-7 shrink-0 bg-white/[.09] px-3 text-[12px] font-semibold text-fg hover:bg-white/[.14]">
          Don't share
        </button>
      )}
      <span className="tabular shrink-0 text-[12px] text-muted">{formatLength(durationOf(entry))}</span>
      {more}
    </div>
  );
}

/** A font drawn in itself, or a filter over a photo. */
export function LookRow({ view, entry, props: { more, marked, template: _, ...props }, menu = true }: { view: TeamView; entry: TeamEntry; props: ItemProps; menu?: boolean }) {
  const font = entry.item.kind === "font";
  return (
    <div role="button" aria-label={`${entry.item.name}, ${font ? "font" : "filter"}`} {...props} className={`${ROW} ${marked ? "bg-white/[.08]" : ""}`}>
      <LookMark entry={entry} className="h-10 w-10 text-[17px]" />
      <div className="flex min-w-0 flex-1 flex-col gap-0.5 text-[12px] text-muted">
        <ItemName view={view} entry={entry} className="text-[13px]" />
        <State view={view} entry={entry}>
          <span className="truncate">{[font ? cutOf(entry) : "Filter", byWhom(entry).replace(/^A/, "a").replace(/^C/, "c")].filter(Boolean).join(", ")}</span>
        </State>
      </div>
      {menu && more}
    </div>
  );
}

export function LookMark({ entry, className }: { entry: TeamEntry; className: string }) {
  if (entry.item.kind === "lut")
    return (
      <span className={`relative shrink-0 overflow-hidden rounded-md bg-raised ${className}`}>
        <ItemPicture entry={entry} />
      </span>
    );
  return (
    <span aria-hidden className={`flex shrink-0 items-center justify-center rounded-md bg-white/[.07] text-fg ${className}`} style={{ fontFamily: fontCss(family(entry)), fontWeight: Number(entry.item.meta.weight) || 400, fontStyle: entry.item.meta.italic ? "italic" : undefined }}>
      {entry.file === "here" ? "Aa" : <Type size={16} className="text-muted" />}
    </span>
  );
}

const SAYS = "right on the takeoff";

export function CaptionSwatch({ entry }: { entry: TeamEntry }) {
  const preset = entry.item.meta.preset as CaptionPreset | undefined;
  return <span className="@container flex h-full w-full items-center justify-center px-3">{preset?.style ? <TextSwatch style={preset.style} label={SAYS} size={20} fit /> : <SwatchBook size={18} className="text-muted" />}</span>;
}

export function CaptionTile({ view, entry, props: { more, marked, template: _, ...props } }: { view: TeamView; entry: TeamEntry; props: ItemProps }) {
  return (
    <div role="button" aria-label={`${entry.item.name}, caption style`} {...props} className={TILE}>
      <div className={`${frame(marked)} h-20`}>
        <CaptionSwatch entry={entry} />
      </div>
      <div className="mt-1.5 flex min-w-0 items-center gap-1 text-[12px] text-muted">
        <div className="flex min-w-0 flex-1 flex-col">
          <ItemName view={view} entry={entry} />
          <State view={view} entry={entry} />
        </div>
        <span className="opacity-0 group-focus-within/item:opacity-100 group-hover/item:opacity-100 has-[.text-fg]:opacity-100">{more}</span>
      </div>
    </div>
  );
}
