import { useEffect, useLayoutEffect, useState, type MouseEvent } from "react";
import { AppWindow, ArrowDownWideNarrow, AudioLines, CalendarDays, Check, ChevronDown, Eye, Film, FolderSearch, Layers2, Monitor, MonitorDot, PictureInPicture2, Plus, SearchX, Trash2, TriangleAlert, UsersRound } from "lucide-react";
import { useShallow } from "zustand/react/shallow";
import { closeSource, openSource, useSource } from "../../lib/source";
import { usedAssets, useEditor } from "../../lib/store";
import { formatDuration } from "../../lib/time";
import { openYoutube } from "../../lib/youtube";
import { useVideoTeam } from "../../lib/teamItems";
import { addToTeam, NO_VIDEOS } from "../../lib/teamShare";
import { silentSong } from "../../lib/songs";
import { SongAgain } from "../team/MissingSong";
import { TeamImages } from "../team/TeamImages";
import { api, errorText } from "../../lib/api";
import { startRecording, useScreen } from "../../lib/screen";
import type { ScreenWindow } from "../../lib/types";
import type { Asset } from "../../lib/types";
import { Chip, FadeImg, Menu, ProgressBar, lockedProps, useLockReason } from "../ui";
import { ImportPlaceholder, ImportTile, KindIcon, addAtPlayhead, addOverlay, addPictureInPicture, assetDragHandler, pickAndImport, pickAndRelink, removeAsset } from "./assets";
import { EmptyShots, useEmptyShots } from "./EmptyShots";
import { ariaKeys, useKeyLabels } from "../../lib/keys";
import { BrandIcon, brandColor } from "../BrandIcons";
import { MAC, WINDOWS } from "../../lib/system";

/** Round action on a media tile; no blur, so a grid of them stays cheap to paint. */
const ACTION = "flex h-[26px] w-[26px] items-center justify-center rounded-full transition-colors duration-[120ms] ease-out aria-disabled:cursor-not-allowed aria-disabled:opacity-40";
const QUIET_ACTION = `bg-black/55 text-white shadow-[inset_0_0_0_1px_rgb(255_255_255/.18)] hover:bg-black/75 aria-disabled:hover:bg-black/55 ${ACTION}`;

/** Who made a file Nuzky brought in, such as one from YouTube, as its own line. */
function credit({ credit: c, kind }: Asset) {
  if (!c) return "";
  const what = kind === "video" ? "Video" : kind === "image" ? "Picture" : "Sound";
  return `\n${what}: ${c.author} · ${c.license === "by" ? `CC BY ${c.licenseVersion}` : "CC0"}`;
}

function MediaItem({ asset }: { asset: Asset }) {
  const thumb = useEditor((s) => s.thumbs[asset.id]);
  const job = useEditor((s) => s.jobs[`audio:${asset.id}`]);
  const epoch = useEditor((s) => s.snap?.sessionEpoch);
  useEffect(() => useEditor.getState().loadThumb(asset.id), [asset.id, asset.path, epoch]);
  const used = useEditor((s) => !!s.snap && usedAssets(s.snap.project).has(asset.id));
  const elsewhere = useEditor((s) => (s.snap?.timelines ?? []).filter((t) => !t.open && t.assetIds.includes(asset.id)).map((t) => `“${t.name}”`).join(", "));
  const missing = useEditor((s) => !!s.snap?.missing.includes(asset.id));
  const preparing = job?.status === "running";
  const shown = useSource((s) => s.asset?.id === asset.id);
  const lock = useLockReason();
  const visual = asset.kind !== "audio";
  const [menu, setMenu] = useState<{ x: number; y: number; keyboard: boolean; opener: HTMLElement | null } | null>(null);
  const team = useVideoTeam()?.team;
  const name = asset.name.replace(/\.[^.]+$/, "");
  const silent = !!silentSong(asset);
  const share = team && [
    {
      label: `Add to ${team.name}`,
      icon: <UsersRound size={15} />,
      run: () => void addToTeam(asset.kind === "audio" ? { team: team.id, kind: "sound", names: [name], rights: true, paths: [asset.path], role: "music" } : { team: team.id, kind: "image", names: [name], rights: false, paths: [asset.path] }),
      disabled: asset.kind === "video" ? NO_VIDEOS : missing ? "Relink the file first" : silent ? "Download the song first" : null,
    },
  ];

  return (
    <>
      <div
        onPointerDown={assetDragHandler(asset.id)}
        aria-current={shown || undefined}
        onClick={(e) => {
          if (e.detail <= 1 && !(e.target as HTMLElement).closest("button")) void openSource(asset);
        }}
        onDoubleClick={() => {
          closeSource();
          void addAtPlayhead(asset.id);
        }}
        onContextMenu={(e) => {
          e.preventDefault();
          setMenu({ x: e.clientX, y: e.clientY, keyboard: false, opener: null });
        }}
        onKeyDown={(e) => {
          if (e.key !== "ContextMenu" && !(e.key === "F10" && e.shiftKey)) return;
          e.preventDefault();
          const r = e.currentTarget.getBoundingClientRect();
          setMenu({ x: r.left + 8, y: r.bottom - 8, keyboard: true, opener: document.activeElement as HTMLElement | null });
        }}
        className="group flex min-w-0 cursor-grab flex-col gap-1.5 active:cursor-grabbing"
        title={
          missing
            ? `${asset.name}\nMissing from ${asset.path}\nRelink shows Nuzky where the file is now`
            : `${asset.name}${credit(asset)}${used ? "\nIn the timeline" : ""}${elsewhere ? `\n${used ? "Also on" : "On"} ${elsewhere}` : ""}\nClick to play it, drag it onto the timeline or press +`
        }
      >
        {/* The hairline is an outline, so it draws over the thumbnail rather than under it. */}
        <div className={`relative aspect-square overflow-hidden rounded-[10px] bg-bg ${shown ? "outline-2 -outline-offset-2 outline-accent" : "outline-1 -outline-offset-1 outline-white/[.08] group-hover:outline-white/[.22]"}`}>
          {missing ? (
            <div className="flex h-full flex-col items-center justify-center gap-1 pb-6 text-warn">
              <TriangleAlert size={22} />
              <span className="text-[11px] font-semibold">Missing</span>
            </div>
          ) : silent ? (
            <div className="flex h-full flex-col items-center justify-center gap-1 pb-6 text-warn">
              <TriangleAlert size={22} />
              <span className="text-[11px] font-semibold">Missing song</span>
            </div>
          ) : asset.kind === "audio" ? (
            <div className="flex h-full items-center justify-center bg-clip-audio/50 text-muted">
              <AudioLines size={26} />
            </div>
          ) : thumb === undefined ? (
            <div className="skeleton h-full w-full" />
          ) : thumb ? (
            <FadeImg src={thumb} alt="" className="h-full w-full object-cover" draggable={false} />
          ) : (
            <div className="flex h-full items-center justify-center text-muted">
              <KindIcon kind={asset.kind} size={24} />
            </div>
          )}
          {preparing && (
            <div className="absolute top-1.5 right-1.5 left-1.5 group-focus-within:right-9 group-hover:right-9">
              <ProgressBar value={job.progress} label={job.label} />
            </div>
          )}
          {!missing && !silent && (
            <span className="tabular absolute right-1 bottom-1 rounded-[4px] bg-black/60 px-1 text-[11px] leading-[15px] font-semibold text-white group-focus-within:opacity-0 group-hover:opacity-0">
              {asset.kind === "image" ? "Image" : formatDuration(asset.part ? asset.part.endUs - asset.part.startUs : asset.durationUs)}
            </span>
          )}
          {used && !preparing && (
            <span aria-hidden className="absolute top-1.5 left-1.5 flex h-4 w-4 items-center justify-center rounded-full bg-black/60 text-white shadow-[inset_0_0_0_1px_rgb(255_255_255/.2)]">
              <Check size={10} strokeWidth={3} />
            </span>
          )}
          <span className="absolute top-1.5 right-1.5 opacity-0 group-focus-within:opacity-100 group-hover:opacity-100">
            <button
              type="button"
              aria-label={`Remove ${asset.name}`}
              title="Remove from project, with its clips"
              onClick={() => removeAsset(asset)}
              {...lockedProps(lock)}
              className={`hover:text-danger aria-disabled:hover:text-white ${QUIET_ACTION}`}
            >
              <Trash2 size={14} />
            </button>
          </span>
          {missing ? (
            <div className="absolute inset-x-0 bottom-0 p-1.5">
              <button
                type="button"
                aria-label={`Relink ${asset.name}`}
                title={lock ?? "Show Nuzky where the file is now"}
                onClick={() => void pickAndRelink(asset)}
                {...lockedProps(lock)}
                className="btn-prominent flex h-[26px] w-full items-center justify-center gap-1.5 rounded-full px-1.5 text-[11px] font-semibold aria-disabled:cursor-not-allowed aria-disabled:opacity-40"
              >
                <FolderSearch size={13} className="shrink-0" />
                <span className="truncate">Relink…</span>
              </button>
            </div>
          ) : silent ? (
            <div className="absolute inset-x-0 bottom-0 p-1.5">
              <SongAgain asset={asset} className="flex h-[26px] w-full items-center justify-center rounded-full bg-black/55 px-1.5 text-[11px] font-semibold text-white shadow-[inset_0_0_0_1px_rgb(255_255_255/.18)] hover:bg-black/75 aria-disabled:cursor-not-allowed aria-disabled:opacity-40" />
            </div>
          ) : (
          <div className="absolute inset-x-0 bottom-0 flex items-end gap-1.5 bg-linear-to-b from-transparent to-black/45 p-1.5 pt-6 opacity-0 group-focus-within:opacity-100 group-hover:opacity-100">
            <button
              type="button"
              aria-label={`Add ${asset.name} at playhead`}
              title="Add at playhead"
              onClick={() => addAtPlayhead(asset.id)}
              {...lockedProps(lock)}
              className={`btn-prominent shrink-0 ${ACTION}`}
            >
              <Plus size={15} />
            </button>
            {visual && (
              <button
                type="button"
                aria-label={`Put ${asset.name} over the video`}
                title="Over the video at the playhead"
                onClick={() => addOverlay(asset.id)}
                {...lockedProps(lock)}
                className="flex h-[26px] min-w-0 flex-1 items-center justify-center rounded-full bg-black/55 px-1.5 text-[11px] font-semibold text-white shadow-[inset_0_0_0_1px_rgb(255_255_255/.18)] transition-colors duration-[120ms] ease-out hover:bg-black/75 aria-disabled:cursor-not-allowed aria-disabled:opacity-40 aria-disabled:hover:bg-black/55"
              >
                <span className="truncate">Overlay</span>
              </button>
            )}
          </div>
          )}
        </div>
        <span className="line-clamp-2 text-[12px] leading-[15px] break-words text-fg/85">{asset.name}</span>
      </div>
      {menu && (
        <Menu
          label={asset.name}
          at={menu}
          keyboard={menu.keyboard}
          onClose={(chose) => {
            if (!chose) menu.opener?.focus({ preventScroll: true });
            setMenu(null);
          }}
          items={[
            ...(missing ? [{ label: "Relink…", icon: <FolderSearch size={15} />, run: () => void pickAndRelink(asset), disabled: lock }, "separator" as const] : []),
            { label: "Add at playhead", icon: <Plus size={15} />, run: () => addAtPlayhead(asset.id), disabled: lock },
            ...(visual
              ? [
                  { label: "Overlay", icon: <Layers2 size={15} />, run: () => addOverlay(asset.id), disabled: lock },
                  { label: "Picture in picture", icon: <PictureInPicture2 size={15} />, run: () => addPictureInPicture(asset.id), disabled: lock },
                ]
              : []),
            { label: "Show in preview", icon: <Eye size={15} />, run: () => void openSource(asset) },
            ...(share ?? []),
            "separator",
            { label: "Remove", icon: <Trash2 size={15} />, run: () => removeAsset(asset), disabled: lock, danger: true },
          ]}
        />
      )}
    </>
  );
}

/** Opens Video from YouTube; beside Import media, as an icon when the panel is narrow. */
function YoutubeTile({ compact = false, className = "" }: { compact?: boolean; className?: string }) {
  const lock = useLockReason();
  return (
    <button
      type="button"
      aria-label="Video from YouTube"
      title={lock ?? "Video from YouTube"}
      onClick={() => openYoutube()}
      {...lockedProps(lock)}
      className={`flex h-9 shrink-0 items-center justify-center gap-2 rounded-[10px] bg-white/[.055] px-4 text-[13px] font-semibold text-fg shadow-[inset_0_0_0_1px_rgb(255_255_255/.07)] transition-colors duration-[120ms] ease-out hover:bg-white/[.09] aria-disabled:cursor-not-allowed aria-disabled:opacity-40 aria-disabled:hover:bg-white/[.055] ${compact ? "@max-[380px]:w-9 @max-[380px]:px-0" : ""} ${className}`}
    >
      <BrandIcon brand="youtube" size={16} color={brandColor("youtube")} />
      <span className={compact ? "@max-[380px]:hidden" : ""}>From YouTube</span>
    </button>
  );
}

const TILE = "flex h-9 shrink-0 items-center justify-center gap-2 rounded-[10px] bg-white/[.055] px-4 text-[13px] font-semibold text-fg shadow-[inset_0_0_0_1px_rgb(255_255_255/.07)] transition-colors duration-[120ms] ease-out hover:bg-white/[.09] aria-disabled:cursor-not-allowed aria-disabled:opacity-40 aria-disabled:hover:bg-white/[.055]";

const windowLabel = (w: ScreenWindow) => (w.title && w.title !== w.app ? `${w.app} · ${w.title}` : w.app);

/**
 * Record screen: a menu of the whole screen and the other apps' windows; the recording then runs until Stop in the top
 * bar, and lands in Media. On Linux the desktop's own question takes the menu's place; Windows has neither yet. Beside Import media and From YouTube it is an icon.
 */
function RecordTile({ compact = false, className = "" }: { compact?: boolean; className?: string }) {
  const lock = useLockReason();
  const recording = useScreen((s) => s.recording);
  const [menu, setMenu] = useState<{ x: number; y: number; keyboard: boolean; windows: ScreenWindow[]; opener: HTMLElement } | null>(null);
  const reason = WINDOWS ? "Nuzky records the screen on macOS and Linux for now" : (lock ?? (recording ? "Stop the recording in the top bar first" : null));
  const open = async (opener: HTMLElement, keyboard: boolean) => {
    if (!MAC) return startRecording(null);
    let windows: ScreenWindow[] = [];
    try {
      windows = await api.screenWindows();
    } catch (e) {
      useEditor.getState().toast({ kind: "error", text: errorText(e) });
      return;
    }
    const r = opener.getBoundingClientRect();
    setMenu({ x: r.left, y: r.bottom + 4, keyboard, windows, opener });
  };
  return (
    <>
      <button
        type="button"
        aria-label="Record screen"
        aria-haspopup={MAC ? "menu" : undefined}
        title={reason ?? "Record the whole screen or one window"}
        onClick={(e) => void open(e.currentTarget, e.detail === 0)}
        {...lockedProps(reason)}
        data-record-screen
        className={`${TILE} ${compact ? "w-9 px-0" : ""} ${className}`}
      >
        <MonitorDot size={16} className="shrink-0 text-muted" />
        {!compact && <span>Record screen</span>}
      </button>
      {menu && (
        <Menu
          label="Record screen"
          at={menu}
          keyboard={menu.keyboard}
          minWidth={240}
          onClose={(chose) => {
            if (!chose) menu.opener.focus({ preventScroll: true });
            setMenu(null);
          }}
          items={[
            { label: "Whole screen", icon: <Monitor size={15} />, run: () => void startRecording(null) },
            ...(menu.windows.length ? (["separator"] as const) : []),
            ...menu.windows.map((w) => ({ label: windowLabel(w), icon: <AppWindow size={15} />, run: () => void startRecording(w) })),
          ]}
        />
      )}
    </>
  );
}

/** The 26 px capsule the date and sort menu buttons share with Chip. */
const MENU_CAPSULE = "flex h-[26px] items-center gap-1.5 rounded-full px-2.5 text-[12px] font-medium transition-colors duration-[120ms] ease-out";

type KindFilter = "all" | "video" | "image" | "audio";
type DateFilter = "any" | "today" | "week" | "month";

const DATE_FILTERS: { value: DateFilter; label: string }[] = [
  { value: "any", label: "Any time" },
  { value: "today", label: "Today" },
  { value: "week", label: "Last 7 days" },
  { value: "month", label: "Last 30 days" },
];

const DATE_LABELS: Record<DateFilter, string> = Object.fromEntries(DATE_FILTERS.map((d) => [d.value, d.label])) as Record<
  DateFilter,
  string
>;

const KIND_FILTERS: { value: KindFilter; label: string }[] = [
  { value: "all", label: "All" },
  { value: "video", label: "Videos" },
  { value: "image", label: "Images" },
  { value: "audio", label: "Audio" },
];

type Sort = "newest" | "oldest" | "name" | "nameDesc" | "kind";

const SORTS: { value: Sort; label: string }[] = [
  { value: "newest", label: "Newest first" },
  { value: "oldest", label: "Oldest first" },
  { value: "name", label: "Name A–Z" },
  { value: "nameDesc", label: "Name Z–A" },
  { value: "kind", label: "Kind" },
];

const SORT_LABELS: Record<Sort, string> = Object.fromEntries(SORTS.map((s) => [s.value, s.label])) as Record<Sort, string>;

/** Where a filter-row menu opens: under its button, marked opened by the keyboard. */
type MenuAnchor = { x: number; y: number; keyboard: boolean; opener: HTMLElement };
type FilterMenu = MenuAnchor & { id: "date" | "sort" };

function anchorMenu(id: FilterMenu["id"], e: MouseEvent<HTMLButtonElement>): FilterMenu {
  const r = e.currentTarget.getBoundingClientRect();
  return { id, x: r.left, y: r.bottom + 4, keyboard: e.detail === 0, opener: e.currentTarget };
}

const byName = (a: Asset, b: Asset) => a.name.localeCompare(b.name, "en", { numeric: true, sensitivity: "base" });
const kindOrder = (kind: Asset["kind"]) => (kind === "video" ? 0 : kind === "image" ? 1 : 2);
const mediaDate = (a: Asset) => a.createdMs || a.addedMs || 0;

function bySort(sort: Sort, a: Asset, b: Asset) {
  switch (sort) {
    case "newest":
      return mediaDate(b) - mediaDate(a) || byName(a, b);
    case "oldest":
      return mediaDate(a) - mediaDate(b) || byName(a, b);
    case "name":
      return byName(a, b);
    case "nameDesc":
      return byName(b, a);
    case "kind":
      return kindOrder(a.kind) - kindOrder(b.kind);
  }
}

export function MediaTab() {
  const { key } = useKeyLabels();
  const assets = useEditor(useShallow((s) => s.snap?.project.assets.filter((a) => !a.emptyShot) ?? []));
  const importing = useEditor((s) => s.importing);
  const [kindFilter, setKindFilter] = useState<KindFilter>("all");
  const [dateFilter, setDateFilter] = useState<DateFilter>("any");
  const [sort, setSort] = useState<Sort>("newest");
  const [filterMenu, setFilterMenu] = useState<FilterMenu | null>(null);
  const projectPath = useEditor((s) => s.snap?.path);
  useLayoutEffect(() => {
    setKindFilter("all");
    setDateFilter("any");
    setSort("newest");
    setFilterMenu(null);
  }, [projectPath]);
  useEffect(() => {
    if (assets.length === 0) setFilterMenu(null);
  }, [assets.length]);
  const now = Date.now();
  const midnight = new Date(now);
  midnight.setHours(0, 0, 0, 0);
  const cutoff = dateFilter === "today" ? midnight.getTime() : dateFilter === "week" ? now - 7 * 86400000 : dateFilter === "month" ? now - 30 * 86400000 : 0;
  const filtered = assets.filter((a) => {
    const at = mediaDate(a);
    return (kindFilter === "all" || a.kind === kindFilter) && (dateFilter === "any" || (at > 0 && at >= cutoff));
  });
  const sorted = [...filtered].sort((a, b) => bySort(sort, a, b));
  // While shots wait for footage, the videos and pictures to drag there come before the template's music.
  const filling = useEmptyShots().length > 0;
  const team = useVideoTeam();
  const listed = filling ? [...sorted].sort((a, b) => Number(a.kind === "audio") - Number(b.kind === "audio")) : sorted;
  const closeFilterMenu = () => {
    filterMenu?.opener.focus({ preventScroll: true });
    setFilterMenu(null);
  };
  const noMatch = assets.length > 0 && filtered.length === 0 && importing.length === 0;
  return (
    <div className="@container flex min-h-0 flex-1 flex-col gap-3.5 pt-3.5">
      <EmptyShots />
      {assets.length === 0 && importing.length === 0 ? (
        // Empty: one invitation in the middle, rather than an import tile above a second frame saying the same.
        <div className="scroll-shown flex min-h-0 flex-1 flex-col overflow-y-auto px-3.5">
          {team && <TeamImages team={team} />}
          <div className="flex shrink-0 grow flex-col items-center justify-center gap-2 p-6 pb-[38px] text-center">
            <Film size={28} className="text-muted" />
            <p className="text-[13px] font-medium text-fg">No media yet</p>
            <p className="max-w-[240px] text-[12px] text-muted">Import videos, music or images, or drop files anywhere on the window.</p>
            <ImportTile label="Import media" hint={key("import")} shortcut={ariaKeys(key("import"))} onClick={() => pickAndImport()} className="mt-3 w-full max-w-[240px]" />
            <YoutubeTile className="w-full max-w-[240px]" />
            <RecordTile className="w-full max-w-[240px]" />
          </div>
        </div>
      ) : (
        <>
          <div className="mx-3.5 flex gap-2">
            <ImportTile label="Import media" hint={key("import")} shortcut={ariaKeys(key("import"))} onClick={() => pickAndImport()} className="min-w-0 flex-1 whitespace-nowrap @max-[440px]:[&>kbd]:hidden" />
            <YoutubeTile compact />
            <RecordTile compact />
          </div>
          {assets.length > 0 && (
            <div className="mx-3.5 flex flex-wrap items-center gap-1.5">
              <div role="group" aria-label="Kind of media" className="flex flex-wrap items-center gap-1.5">
                {KIND_FILTERS.map((f) => (
                  <Chip key={f.value} pressed={kindFilter === f.value} onClick={() => setKindFilter(f.value)}>
                    {f.label}
                  </Chip>
                ))}
              </div>
              <button
                type="button"
                aria-haspopup="menu"
                aria-expanded={filterMenu?.id === "date"}
                title="Filter by date"
                onClick={(e) => setFilterMenu(anchorMenu("date", e))}
                className={`${MENU_CAPSULE} ${
                  dateFilter !== "any"
                    ? "bg-accent/[.18] text-fg shadow-[inset_0_0_0_1px_rgb(41_151_255/.5)] hover:brightness-125"
                    : "bg-white/[.06] text-muted hover:text-fg"
                }`}
              >
                <CalendarDays size={13} className="shrink-0" />
                <span>{DATE_LABELS[dateFilter]}</span>
                <ChevronDown size={12} className="shrink-0" />
              </button>
              {filterMenu?.id === "date" && (
                <Menu
                  label="Date"
                  at={filterMenu}
                  keyboard={filterMenu.keyboard}
                  onClose={closeFilterMenu}
                  items={DATE_FILTERS.map((d) => ({
                    label: d.label,
                    checked: dateFilter === d.value,
                    run: () => setDateFilter(d.value),
                  }))}
                />
              )}
              <button
                type="button"
                aria-haspopup="menu"
                aria-expanded={filterMenu?.id === "sort"}
                title="Sort media"
                onClick={(e) => setFilterMenu(anchorMenu("sort", e))}
                className={`${MENU_CAPSULE} bg-white/[.06] text-muted hover:text-fg`}
              >
                <ArrowDownWideNarrow size={13} className="shrink-0" />
                <span>{SORT_LABELS[sort]}</span>
                <ChevronDown size={12} className="shrink-0" />
              </button>
              {filterMenu?.id === "sort" && (
                <Menu
                  label="Sort by"
                  at={filterMenu}
                  keyboard={filterMenu.keyboard}
                  onClose={closeFilterMenu}
                  items={SORTS.map((s) => ({
                    label: s.label,
                    checked: sort === s.value,
                    run: () => setSort(s.value),
                  }))}
                />
              )}
            </div>
          )}
          {noMatch ? (
            <div className="flex min-h-0 flex-1 flex-col items-center justify-center gap-1.5 p-6 text-center">
              <SearchX size={22} className="text-muted" />
              <p className="text-[13px] font-medium text-fg">No media matches these filters</p>
              <p className="text-[12px] text-muted">Try another kind or date.</p>
              <button
                type="button"
                onClick={() => {
                  setKindFilter("all");
                  setDateFilter("any");
                }}
                className="mt-1 text-[12px] font-medium text-accent transition-colors duration-[120ms] ease-out hover:brightness-125"
              >
                Clear filters
              </button>
            </div>
          ) : (
            <div className="scroll-shown grid min-h-0 grid-cols-[repeat(auto-fill,minmax(106px,1fr))] content-start gap-x-2 gap-y-3 overflow-y-auto px-3.5 pb-6">
              {team && (
                <>
                  <div className="col-span-full">
                    <TeamImages team={team} />
                  </div>
                  <h3 className="col-span-full flex items-baseline gap-1.5 text-[13px] font-semibold text-fg">
                    This video <span className="tabular text-[12px] font-normal text-muted">{listed.length}</span>
                  </h3>
                </>
              )}
              {listed.map((a) => (
                <MediaItem key={a.id} asset={a} />
              ))}
              {importing.map((i) => (
                <ImportPlaceholder key={i.key} name={i.name} onStop={i.stop} />
              ))}
            </div>
          )}
        </>
      )}
    </div>
  );
}
