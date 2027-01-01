import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { AppWindow, ArrowDownWideNarrow, AudioLines, Check, Eye, Film, FolderSearch, Layers2, Monitor, MonitorDot, PictureInPicture2, Plus, SearchX, Trash2, TriangleAlert, UsersRound, X } from "lucide-react";
import { useShallow } from "zustand/react/shallow";
import { closeSource, openSource, useSource } from "../../lib/source";
import { KINDS, PERIODS, SORTS, showAllMedia, useMediaView, useViewOf, viewed } from "../../lib/mediaView";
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
import { Chip, FadeImg, IconButton, LockReason, Menu, ProgressBar, lockedProps, useLockReason } from "../ui";
import { ImportPlaceholder, ImportTile, KindIcon, addAtPlayhead, addOverlay, addPictureInPicture, assetDragHandler, pickAndImport, pickAndRelink, removeAsset } from "./assets";
import { EmptyShots, useEmptyShots } from "./EmptyShots";
import { ariaKeys, useKeyLabels } from "../../lib/keys";
import { BrandIcon, brandColor } from "../BrandIcons";
import { LINUX } from "../../lib/system";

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
 * bar, and lands in Media. On Wayland the desktop's own question takes the menu's place. Beside Import media and From YouTube it is an icon.
 */
function RecordTile({ compact = false, className = "" }: { compact?: boolean; className?: string }) {
  const lock = useLockReason();
  const recording = useScreen((s) => s.recording);
  const [menu, setMenu] = useState<{ x: number; y: number; keyboard: boolean; windows: ScreenWindow[]; opener: HTMLElement } | null>(null);
  const reason = lock ?? (recording ? "Stop the recording in the top bar first" : null);
  const open = async (opener: HTMLElement, keyboard: boolean) => {
    let windows: ScreenWindow[] | null;
    try {
      windows = await api.screenWindows();
    } catch (e) {
      useEditor.getState().toast({ kind: "error", text: errorText(e) });
      return;
    }
    if (!windows) return startRecording(null);
    const r = opener.getBoundingClientRect();
    setMenu({ x: r.left, y: r.bottom + 4, keyboard, windows, opener });
  };
  return (
    <>
      <button
        type="button"
        aria-label="Record screen"
        aria-haspopup={LINUX ? undefined : "menu"}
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

/** Where the focus goes when the control that had it goes away with the filter. */
const focusSort = () => document.querySelector<HTMLElement>("[data-media-sort]")?.focus({ preventScroll: true });

/** Which kinds Media shows, and a menu of the order and the time the files are from. */
function MediaFilters({ assets, view }: { assets: Asset[]; view: ReturnType<typeof useViewOf>["view"] }) {
  const [menu, setMenu] = useState<{ x: number; y: number; keyboard: boolean; opener: HTMLElement } | null>(null);
  const close = () => {
    menu?.opener.focus({ preventScroll: true });
    setMenu(null);
  };
  const kinds = KINDS.filter((k) => view.kind === k.value || assets.some((a) => a.kind === k.value));
  const sorted = SORTS.find((s) => s.value === view.sort)!.label;
  const period = PERIODS.find((p) => p.value === view.period)!.short;
  return (
    <div className="mx-3.5 flex items-start gap-1.5">
      <div role="group" aria-label="Show only" className="flex min-w-0 flex-1 flex-wrap gap-1.5">
        {kinds.length > 1 &&
          kinds.map((k) => (
            <Chip key={k.value} pressed={view.kind === k.value} onClick={() => useMediaView.setState({ kind: view.kind === k.value ? null : k.value })}>
              {k.label}
            </Chip>
          ))}
        {view.period !== "any" && (
          <Chip pressed aria-label={`${period}, show any time`} title="Show any time" onClick={() => { useMediaView.setState({ period: "any" }); focusSort(); }} className="flex items-center gap-1 pr-2!">
            {period} <X size={12} />
          </Chip>
        )}
      </div>
      <IconButton
        label={`Sort and filter (${sorted})`}
        data-media-sort
        aria-haspopup="menu"
        aria-expanded={!!menu}
        onClick={(e) => {
          const r = e.currentTarget.getBoundingClientRect();
          setMenu({ x: r.right, y: r.bottom + 4, keyboard: e.detail === 0, opener: e.currentTarget });
        }}
        className={`h-[26px]! w-[26px]! ${view.sort !== "added" ? "text-accent!" : ""}`}
      >
        <ArrowDownWideNarrow size={15} />
      </IconButton>
      {menu && (
        <Menu
          label="Sort and filter"
          at={{ ...menu, align: "end" }}
          keyboard={menu.keyboard}
          minWidth={180}
          onClose={close}
          items={[
            ...SORTS.map((s) => ({ label: s.label, checked: view.sort === s.value, run: () => useMediaView.setState({ sort: s.value }) })),
            "separator" as const,
            ...PERIODS.map((p) => ({ label: p.label, checked: view.period === p.value, run: () => useMediaView.setState({ period: p.value }) })),
          ]}
        />
      )}
    </div>
  );
}

export function MediaTab() {
  const { key } = useKeyLabels();
  const assets = useEditor(useShallow((s) => s.snap?.project.assets.filter((a) => !a.emptyShot) ?? []));
  const importing = useEditor((s) => s.importing);
  const epoch = useEditor((s) => s.snap?.sessionEpoch);
  const { view, ready } = useViewOf(assets, epoch);
  const shown = useMemo(() => (ready ? viewed(assets, view) : assets), [assets, view, ready]);
  const grid = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    grid.current?.scrollTo(0, 0);
  }, [view.kind, view.period, view.sort]);
  // While shots wait for footage, the videos and pictures to drag there come before the template's music.
  const filling = useEmptyShots().length > 0;
  const team = useVideoTeam();
  const listed = filling ? [...shown].sort((a, b) => Number(a.kind === "audio") - Number(b.kind === "audio")) : shown;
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
          {assets.length > 1 && (
            <LockReason.Provider value={null}>
              <MediaFilters assets={assets} view={view} />
            </LockReason.Provider>
          )}
          <div ref={grid} className="scroll-shown grid min-h-0 grid-cols-[repeat(auto-fill,minmax(106px,1fr))] content-start gap-x-2 gap-y-3 overflow-y-auto px-3.5 pb-6">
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
            {listed.length === 0 && importing.length === 0 && (
              <div className="col-span-full flex flex-col items-center gap-1.5 px-6 py-10 text-center">
                <SearchX size={22} className="text-muted" />
                <p className="text-[13px] font-medium text-fg">No media matches</p>
                <button type="button" onClick={() => { showAllMedia(); focusSort(); }} className="text-[12px] font-medium text-accent transition-colors duration-[120ms] ease-out hover:brightness-125">
                  Show all media
                </button>
              </div>
            )}
            {importing.map((i) => (
              <ImportPlaceholder key={i.key} name={i.name} onStop={i.stop} />
            ))}
          </div>
        </>
      )}
    </div>
  );
}
