import { useEffect, useMemo, useRef, useState, type KeyboardEvent, type PointerEvent, type ReactNode } from "react";
import { showInFolder } from "../../lib/folder";
import {
  AlertCircle,
  ArrowDownWideNarrow,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  Clapperboard,
  Copy,
  Folder,
  FolderInput,
  FolderOpen,
  Settings,
  FolderPlus,
  GalleryVerticalEnd,
  Film,
  Info,
  LayoutGrid,
  LayoutTemplate,
  ListChecks,
  Loader2,
  Pencil,
  Plus,
  Search,
  Sparkles,
  Trash2,
  Upload,
  X,
  SwatchBook,
  House,
  UserRound,
  Users,
} from "lucide-react";
import { followPointer } from "../../lib/drag";
import { addDraftFolder, findDrafts, useCapCut } from "../../lib/capcut";
import { useStyle } from "../../lib/style";
import { StylePage } from "../style/StylePage";
import { openSaveTemplate, showTemplates, useTemplates } from "../../lib/templates";
import { TemplatesPage, TemplatesSection } from "../templates/TemplatesPage";
import { AiPanel } from "../ai/AiPanel";
import {
  blocked,
  createCollection,
  deleteCollection,
  duplicateProject,
  fold,
  matches,
  makePersonal,
  moveToCollection,
  newProject,
  openProject,
  openProjectFile,
  onlyPristine,
  periodOf,
  pickOneVideo,
  pickVideosForNewProject,
  refreshLibrary,
  renameCollection,
  setSort,
  showEditor,
  trashBlocked,
  trashProjects,
  undoLastToast,
  useLibrary,
  useSaidSearch,
  unreadable,
} from "../../lib/library";
import { FORMATS } from "../../lib/presets";
import { openReelsToFind } from "../../lib/reels";
import { useAgent } from "../../lib/agent";
import { SETUP_STEPS, useSetup, stepsLeft } from "../../lib/setup";
import { startIntro } from "../../lib/intro";
import { FormatShape } from "../FormatShape";
import { useEditor } from "../../lib/store";
import { formatLength } from "../../lib/time";
import { quotedAfter } from "../../lib/transcript";
import type { NearbyProject, Collection, LibraryProject, Said, Team } from "../../lib/types";
import { JobIndicator } from "../TopBar";
import { AiRunCapsule } from "../AiRunCapsule";
import { ExportCapsule } from "../ExportCapsule";
import { ShareButton } from "../ShareDialog";
import { Button, IconButton, Menu, type MenuEntry } from "../ui";
import { CAPSULE, CARD_GRID, PageHeader } from "./PageHeader";
import { CARD_BOX, ProjectCard } from "./ProjectCard";
import { DraftsSection } from "./Drafts";
import { Poster } from "./Poster";
import { VersionRow } from "../Updates";
import { FeedbackButton } from "../Feedback";
import { useWindowSize } from "../../lib/dock";
import { topBar } from "../../lib/layout";
import { useWindowButtons } from "../../lib/window";
import { openSettings } from "../../lib/settings";
import { openPalette } from "../../lib/palette";
import { actionOf, chordsOf, keysOf, systemKey, useKeys } from "../../lib/keys";
import { useAccount } from "../../lib/account";
import { Avatar } from "../Avatar";
import { phonesHere, refreshNearby, useNearby } from "../../lib/nearby";
import { ArrivingCard, CopyingLine } from "./Nearby";
import { keyLabel } from "../settings/KeysPane";
import { useSyncedLabel } from "../settings/AccountPane";
import { TRASH } from "../../lib/system";
import { ended, forgetLeft, hasTeams, listedIn, loadTeamItems, openTeamHome, teamOf, useTeams, waitingProposals } from "../../lib/teams";
import { openNewTeam, teamDialogOpen } from "../../lib/teamHome";
import { HomeTeamSwitcher } from "../TeamSwitcher";
import { ItemPane, closeItem } from "../team/ItemPane";
import { TeamHome, TeamTemplates, useTeamTemplates } from "../team/TeamHome";
import { TeamMark } from "../team/TeamMark";
import { talkBlocked, useTalkBlocked } from "../../lib/teamVideo";

type MenuState = { items: MenuEntry[]; at: { x: number; y: number; align?: "start" | "end"; above?: boolean }; label: string; keyboard: boolean; back: HTMLElement | null; /** The card it acts on. */ target?: string };

function newProjectItems(): MenuEntry[] {
  return [
    ...FORMATS.map((f) => ({ label: `Empty ${f.label}`, shortcut: f.hint, icon: <FormatShape width={f.width} height={f.height} size={14} />, run: () => newProject(f.width, f.height) })),
    "separator" as const,
    { label: "From videos…", shortcut: "First video's format", icon: <Film size={15} />, run: () => void pickVideosForNewProject() },
    { label: "From a template…", shortcut: "Your shots in a ready cut", icon: <LayoutTemplate size={15} />, run: showTemplates },
    { label: "From a CapCut draft…", shortcut: "Its cut, captions and zooms", icon: <FolderInput size={15} />, run: () => void addDraftFolder() },
    { label: "Reels from a long video…", shortcut: "The moments, found for you", icon: <GalleryVerticalEnd size={15} />, run: () => void pickOneVideo(openReelsToFind) },
  ];
}

const byName = new Intl.Collator("en", { numeric: true, sensitivity: "base" });


/** The AI panel works on the open project, so the projects have no AI of their own; on Your style it opens beside the style. */
function toggleStyleChat() {
  useStyle.setState((s) => ({ chatOpen: !s.chatOpen }));
}

function AiButton() {
  const working = useAgent((s) => s.status !== "idle");
  const blocked = useTalkBlocked();
  const open = useStyle((s) => s.chatOpen) && !blocked;
  const title = blocked ?? `${open ? "Close the AI" : "Talk about your style with the AI"} (${systemKey("Ctrl+J")})`;
  return (
    <Button
      variant={open ? "accent" : "ghost"}
      pill
      aria-pressed={open}
      disabled={!!blocked}
      disabledReason={blocked ?? undefined}
      title={working && !blocked ? `${title}. It is still working.` : title}
      onClick={toggleStyleChat}
      className={`h-[34px] gap-[7px] font-medium! ${open ? "px-3.5" : "w-[94px] px-0 text-fg/[.87]! shadow-[inset_0_0_0_1px_rgb(255_255_255/.08)] hover:text-fg!"}`}
    >
      {working && !open ? <Loader2 size={16} className="animate-spin text-accent" /> : <Sparkles size={16} className={open ? "text-accent" : "text-muted"} />}
      {open ? "AI" : "Ask AI"}
    </Button>
  );
}

/** The AI beside Your style: what the creator says there is about their style. */
function StyleChat() {
  const panel = useRef<HTMLElement>(null);
  return <AiPanel about="style" panelRef={panel} className="mr-2 w-[340px] shrink-0" onClose={() => useStyle.setState({ chatOpen: false })} />;
}

export function Home() {
  const all = useLibrary((s) => s.projects);
  const team = useTeams((s) => teamOf(s.view, s.shown)?.team ?? null);
  const teamTab = useTeams((s) => s.tab);
  const teamItem = useTeams((s) => s.item);
  const projects = useMemo(() => all?.filter((p) => listedIn(p, team?.id ?? null)) ?? null, [all, team?.id]);
  const collections = useLibrary((s) => s.collections);
  const filter = useLibrary((s) => s.filter);
  const page = useLibrary((s) => s.page);
  usePageOfTeam(team?.id ?? null);
  const talk = useTalkBlocked();
  const chatOpen = useStyle((s) => s.chatOpen) && !talk;
  const sort = useLibrary((s) => s.sort);
  const selection = useLibrary((s) => s.selection);
  const loadError = useLibrary((s) => s.loadError);
  const current = useEditor((s) => s.snap);
  const fileDrag = useEditor((s) => s.fileDrag);
  const [query, setQuery] = useState("");
  const said = useSaidSearch(query, filter === "all" ? null : filter);
  const [menu, setMenu] = useState<MenuState | null>(null);
  const [drag, setDrag] = useState<{ paths: string[]; x: number; y: number; over: string | null } | null>(null);
  const grid = useRef<HTMLDivElement>(null);
  const [focusPath, setFocusPath] = useState<string | null>(null);
  const [creating, setCreating] = useState<string[] | null>(null);
  const draggedAt = useRef(0);

  useEffect(() => {
    void refreshLibrary();
    // Files may have changed while Nuzky was in the background; a list a few seconds old is kept.
    const onFocus = () => void refreshLibrary(3000);
    window.addEventListener("focus", onFocus);
    // The open project is saved a moment after its last change, often after the list showed it as it was.
    const offSaved = useEditor.subscribe((s, prev) => {
      if (s.saveState === "saved" && prev.saveState !== "saved") void refreshLibrary();
    });
    return () => {
      window.removeEventListener("focus", onFocus);
      offSaved();
    };
  }, []);

  const handed = useLibrary((s) => s.handoffQuery);
  useEffect(() => {
    if (handed === null) return;
    setQuery(handed);
    useLibrary.setState({ handoffQuery: null });
  }, [handed]);

  const collectionOf = (id: string | null) => collections.find((c) => c.id === id);
  const searching = query.trim().length > 0;
  // A search from the palette goes through all projects, whoever they are for.
  const pool = searching && filter === "all" ? all : projects;
  const inView = useMemo(() => (pool ?? []).filter((p) => filter === "all" || p.collection === filter), [pool, filter]);
  const sorted = useMemo(() => (sort === "name" ? [...inView].sort((a, b) => byName.compare(a.name, b.name)) : inView), [inView, sort]);
  const found = useMemo(() => (searching ? sorted.filter((p) => matches(p, query, collections)) : sorted), [sorted, searching, query, collections]);
  const fresh = filter === "all" && !searching && onlyPristine(projects, current);
  const firstRun = fresh && !team;
  const hits = useMemo(
    () => (said.result && said.query === query ? said.result.hits.filter((h) => inView.some((p) => p.path === h.path)) : []),
    [said, query, inView],
  );

  // Focus follows a card asked for, such as a new duplicate, once it is listed.
  const focusAsked = useLibrary((s) => s.focusPath);
  useEffect(() => {
    if (!focusAsked || !found.some((p) => p.path === focusAsked)) return;
    setFocusPath(focusAsked);
    useLibrary.setState({ focusPath: null });
    requestAnimationFrame(() => {
      const card = cardEl(focusAsked);
      card?.focus();
      card?.scrollIntoView({ block: "nearest" });
    });
  }, [focusAsked, found]);

  const tabStop = found.some((p) => p.path === focusPath) ? focusPath : (found.find((p) => p.path === current?.path) ?? found[0])?.path;
  const cardEl = (path: string) => grid.current?.querySelector<HTMLElement>(`[data-path="${CSS.escape(path)}"]`) ?? null;

  const select = (paths: string[]) => useLibrary.setState({ selection: paths });
  const toggle = (p: LibraryProject, range: boolean) => {
    const sel = useLibrary.getState().selection;
    if (range && sel.length > 0) {
      const from = found.findIndex((x) => x.path === sel[sel.length - 1]);
      const to = found.findIndex((x) => x.path === p.path);
      const span = found.slice(Math.min(from, to), Math.max(from, to) + 1).map((x) => x.path);
      select([...new Set([...sel, ...span])]);
    } else select(sel.includes(p.path) ? sel.filter((x) => x !== p.path) : [...sel, p.path]);
    setFocusPath(p.path);
  };
  const open = (p: LibraryProject) => {
    if (Date.now() - draggedAt.current < 300) return;
    const reason = blocked(p);
    if (reason) return useEditor.getState().toast({ kind: "info", text: reason });
    openProject(p);
  };

  const showMenu = (items: MenuEntry[], at: MenuState["at"], label: string, keyboard: boolean, target?: string) =>
    setMenu({ items, at, label, keyboard, target, back: document.activeElement instanceof HTMLElement ? document.activeElement : null });
  const closeMenu = () => {
    menu?.back?.focus();
    setMenu(null);
  };

  const cardMenu = (p: LibraryProject): MenuEntry[] => {
    const sel = selection.includes(p.path) && selection.length > 1 ? selection : [p.path];
    const many = sel.length > 1;
    const reason = blocked(p);
    const shared = (useLibrary.getState().projects ?? []).filter((x) => sel.includes(x.path)).map((x) => x.collection);
    const same = shared.every((c) => c === shared[0]) ? shared[0] : undefined;
    return [
      { label: "Open", icon: <FolderOpen size={15} />, keys: "Enter", run: () => open(p), disabled: many ? "Open one project at a time." : reason },
      { label: "Rename", icon: <Pencil size={15} />, keys: "F2", run: () => useLibrary.setState({ renaming: p.path }), disabled: many ? "Rename one project at a time." : reason },
      { label: "Duplicate", icon: <Copy size={15} />, keys: systemKey("Ctrl+D"), run: () => void duplicateProject(p), disabled: many ? "Duplicate one project at a time." : unreadable(p) ? reason : null },
      {
        label: "Move to collection",
        icon: <FolderInput size={15} />,
        disabled: unreadable(p) ? reason : null,
        submenu: [
          { label: "No collection", checked: same === null, run: () => void moveToCollection(sel, null) },
          ...collections.map((c) => ({ label: c.name, checked: same === c.id, run: () => void moveToCollection(sel, c.id) })),
          "separator" as const,
          { label: "New collection…", icon: <FolderPlus size={15} />, run: () => setCreating(sel) },
        ],
      },
      {
        label: "Save as a template…",
        icon: <LayoutTemplate size={15} />,
        run: () => openSaveTemplate(p),
        disabled: many ? "Save one project at a time." : (reason ?? (p.durationUs > 0 ? null : "The project has nothing on its timeline.")),
      },
      ...(p.team && p.teamLeft
        ? [
            {
              label: many ? `Make ${sel.length} personal` : "Make it personal",
              icon: <UserRound size={15} />,
              disabled: reason,
              run: () => void makePersonal((useLibrary.getState().projects ?? []).filter((x) => sel.includes(x.path) && x.team && x.teamLeft)),
            },
          ]
        : []),
      { label: "Show in folder", icon: <Folder size={15} />, run: () => void showInFolder(p.path), disabled: many ? "Show one project at a time." : null },
      "separator",
      {
        label: many ? `Move ${sel.length} to ${TRASH}` : `Move to ${TRASH}`,
        icon: <Trash2 size={15} />,
        keys: "Delete",
        danger: true,
        run: () => void trashProjects(sel),
        disabled: trashBlocked(sel) ?? (p.state === "busy" ? reason : null),
      },
    ];
  };

  const openCardMenu = (p: LibraryProject, at: MenuState["at"], keyboard: boolean) => {
    if (!selection.includes(p.path)) select([]);
    setFocusPath(p.path);
    showMenu(cardMenu(p), at, p.name, keyboard, p.path);
  };

  /** Dragging cards onto a collection in the sidebar moves them there. */
  const startDrag = (p: LibraryProject, e: PointerEvent<HTMLDivElement>) => {
    const start = { x: e.clientX, y: e.clientY };
    const paths = selection.includes(p.path) ? selection : [p.path];
    let dragging = false;
    const target = (x: number, y: number) => document.elementFromPoint(x, y)?.closest<HTMLElement>("[data-drop]")?.dataset.drop ?? null;
    followPointer({
      move: (ev) => {
        if (!dragging && Math.hypot(ev.clientX - start.x, ev.clientY - start.y) > 5) dragging = !unreadable(p);
        if (dragging) setDrag({ paths, x: ev.clientX, y: ev.clientY, over: target(ev.clientX, ev.clientY) });
      },
      up: (ev) => {
        if (!dragging) return;
        draggedAt.current = Date.now();
        setDrag(null);
        const over = target(ev.clientX, ev.clientY);
        if (over) void moveToCollection(paths, over);
      },
      cancel: () => setDrag(null),
    });
  };

  /** Arrow keys move between cards by where they sit, Enter opens, Space selects. */
  const onGridKey = (e: KeyboardEvent<HTMLDivElement>) => {
    const el = (e.target as HTMLElement).closest<HTMLElement>("[data-path]");
    const p = el && found.find((x) => x.path === el.dataset.path);
    if (!el || !p) return;
    const mod = e.ctrlKey || e.metaKey;
    const go = (path: string | undefined) => {
      if (!path) return;
      e.preventDefault();
      setFocusPath(path);
      const card = cardEl(path);
      card?.focus();
      card?.scrollIntoView({ block: "nearest" });
    };
    const cards = [...(grid.current?.querySelectorAll<HTMLElement>("[data-path]") ?? [])];
    const index = cards.indexOf(el);
    const vertical = (dir: 1 | -1) => {
      const r = el.getBoundingClientRect();
      const rows = cards.filter((c) => (dir === 1 ? c.getBoundingClientRect().top > r.bottom : c.getBoundingClientRect().bottom < r.top));
      if (rows.length === 0) return undefined;
      const row = dir === 1 ? Math.min(...rows.map((c) => c.getBoundingClientRect().top)) : Math.max(...rows.map((c) => c.getBoundingClientRect().top));
      const centre = (c: HTMLElement) => c.getBoundingClientRect().left + c.getBoundingClientRect().width / 2;
      return rows
        .filter((c) => Math.abs(c.getBoundingClientRect().top - row) < 4)
        .sort((a, b) => Math.abs(centre(a) - centre(el)) - Math.abs(centre(b) - centre(el)))[0]?.dataset.path;
    };
    if (e.key === "ArrowRight") go(cards[index + 1]?.dataset.path);
    else if (e.key === "ArrowLeft") go(cards[index - 1]?.dataset.path);
    else if (e.key === "ArrowDown") go(vertical(1));
    else if (e.key === "ArrowUp") go(vertical(-1));
    else if (e.key === "Home") go(cards[0]?.dataset.path);
    else if (e.key === "End") go(cards[cards.length - 1]?.dataset.path);
    else if (e.key === "Enter") {
      e.preventDefault();
      open(p);
    } else if (e.key === " ") {
      e.preventDefault();
      toggle(p, e.shiftKey);
    } else if (e.key === "F2" && !blocked(p)) {
      e.preventDefault();
      useLibrary.setState({ renaming: p.path });
    } else if (e.key === "Delete" || e.key === "Backspace") {
      e.preventDefault();
      void trashProjects(selection.length > 0 ? selection : [p.path]);
    } else if (mod && e.key.toLowerCase() === "a") {
      e.preventDefault();
      select(found.map((x) => x.path));
    } else if (mod && e.key.toLowerCase() === "d" && !unreadable(p)) {
      e.preventDefault();
      void duplicateProject(p);
    } else if (e.key === "ContextMenu" || (e.shiftKey && e.key === "F10")) {
      e.preventDefault();
      const r = el.getBoundingClientRect();
      openCardMenu(p, { x: r.left + 12, y: r.top + 24 }, true);
    } else if (e.key === "Escape" && selection.length > 0) {
      e.preventDefault();
      e.stopPropagation();
      select([]);
    }
  };

  // Keys of the home screen: Esc clears the search or goes back to the editor, typing opens the palette.
  useEffect(() => {
    const onKey = (e: globalThis.KeyboardEvent) => {
      if (menu || useEditor.getState().launcherOpen || useLibrary.getState().pendingSwitch || document.querySelector("dialog[open]") || teamDialogOpen() || useStyle.getState().learnOpen || useTemplates.getState().saving || useSetup.getState().open) return;
      const typing = e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement;
      // The style page's fields take what is typed.
      const style = useLibrary.getState().page === "style";
      const mod = e.ctrlKey || e.metaKey;
      const key = e.key.toLowerCase();
      if (e.key === "Escape" && !typing) {
        if (searching) setQuery("");
        else if (useLibrary.getState().selection.length > 0) select([]);
        else if (useLibrary.getState().page === "team" && useTeams.getState().item) closeItem();
        else showEditor();
      } else if (mod && (key === "k" || key === "f")) {
        e.preventDefault();
        openPalette(searching && !style ? query : "");
      } else if (mod && key === "z" && !e.shiftKey && !typing) {
        // Undo here takes back the last Trash, move or deleted collection, while its toast still offers it.
        if (undoLastToast()) e.preventDefault();
      } else if (mod && key === "j" && (style || talksOfTeam()) && !talkBlocked()) {
        e.preventDefault();
        toggleStyleChat();
      } else if (mod && key === "o") {
        e.preventDefault();
        void openProjectFile();
      } else if (mod && key === "n") {
        e.preventDefault();
        const r = document.querySelector("[data-new-project]")?.getBoundingClientRect();
        if (r) showMenu(newProjectItems(), { x: r.right, y: r.bottom + 6, align: "end" }, "New project", true);
      } else if (actionOf(chordsOf(e)) === "projects" && (!typing || mod || e.altKey)) {
        e.preventDefault();
        openPalette();
      } else if (!typing && !style && !mod && !e.altKey && e.key.length === 1 && e.key !== " ") {
        // Typing anywhere opens the palette with what was typed.
        e.preventDefault();
        openPalette(e.key);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });

  const place = filter === "all" ? "Projects" : (collectionOf(filter)?.name ?? "Projects");
  const title = searching ? `Results for “${query.trim()}”` : place;
  const draftCount = useCapCut((s) => s.drafts?.length ?? 0);
  const keyOnHome = useHomeKey();
  const sections = useMemo(() => {
    // A few projects need no groups: each card says when it was opened.
    if (searching || sort === "name" || found.length < 12) return [{ title: null as string | null, items: found }];
    const groups: { title: string | null; items: LibraryProject[] }[] = [];
    for (const p of found) {
      const period = periodOf(p.modifiedMs);
      const last = groups[groups.length - 1];
      if (last?.title === period) last.items.push(p);
      else groups.push({ title: period, items: [p] });
    }
    return groups;
  }, [found, searching, sort]);

  const buttonsInBar = useWindowButtons((s) => s.inBar);
  useEffect(refreshNearby, []);
  const arriving = useNearby((s) => s.status?.there) ?? NONE;
  return (
    <div className="flex h-full flex-col bg-bg" aria-label="Projects">
      <header data-tauri-drag-region="deep" className={`flex shrink-0 items-center gap-2 pr-2 ${buttonsInBar ? "pl-[92px]" : "pl-2"}`} style={{ height: topBar(useWindowSize().h) }}>
        <button
          type="button"
          title="Back to the editor (Esc)"
          onClick={() => showEditor()}
          className={`${CAPSULE} max-w-[340px] min-w-0 pr-3.5 pl-2.5 shadow-[inset_0_1px_0_rgb(255_255_255/.05),inset_0_0_0_1px_rgb(255_255_255/.09)]`}
        >
          <ChevronLeft size={15} className="shrink-0" />
          <span className="truncate">{current?.project.name ?? "Editor"}</span>
        </button>
        <div className="flex items-center gap-px [&_.icon-btn]:text-muted [&_.icon-btn:hover]:text-fg">
          <FeedbackButton />
          <ShareButton />
        </div>
        <div className="flex-1" />
        <AiRunCapsule />
        <JobIndicator />
        <ExportCapsule home />
        {(page === "style" || (page === "team" && teamTab === "style" && !teamItem && chatOpen)) && <AiButton />}
      </header>
      <div className="relative flex min-h-0 flex-1 gap-1.5 pb-2 pl-2">
        <Sidebar projects={projects} team={team} drag={drag} creating={creating} setCreating={setCreating} showMenu={showMenu} paletteKey={keyOnHome} />
        <main className="relative flex min-w-0 flex-1 flex-col" aria-label={page === "team" ? "Team home" : page === "style" ? "Your style" : page === "templates" ? "Templates" : page === "drafts" ? "CapCut drafts" : searching ? title : place}>
          {page === "team" ? (
            <TeamHome />
          ) : page === "style" ? (
            <StylePage />
          ) : page === "templates" ? (
            <TemplatesPage />
          ) : (
            <>
          <PageHeader
            title={page === "drafts" ? "CapCut drafts" : title}
            detail={
              page === "drafts"
                ? draftCount > 0 && (draftCount === 1 ? "1 draft on this computer" : `${draftCount} drafts on this computer`)
                : projects && !searching && <CopyingLine>{!fresh && (inView.length === 1 ? "1 project" : `${inView.length} projects`)}</CopyingLine>
            }
            beside={
              searching &&
              page === "projects" && (
                <IconButton round label="Clear search (Esc)" onClick={() => setQuery("")} className="h-7 w-7 shrink-0">
                  <X size={15} />
                </IconButton>
              )
            }
          >
            {page === "drafts" ? (
              draftCount > 0 && (
                <button type="button" onClick={() => void addDraftFolder()} className={`${CAPSULE} shrink-0 px-3.5`}>
                  <FolderPlus size={15} className="text-muted" /> Add a draft folder…
                </button>
              )
            ) : (
              <>
                {!fresh && (
                  <button
                    type="button"
                    aria-haspopup="menu"
                    title="Sort projects"
                    onClick={(e) => {
                      const r = e.currentTarget.getBoundingClientRect();
                      showMenu(
                        [
                          { label: "Last edited", checked: sort === "opened", run: () => setSort("opened") },
                          { label: "Name", checked: sort === "name", run: () => setSort("name") },
                        ],
                        { x: r.right, y: r.bottom + 6, align: "end" },
                        "Sort by",
                        e.detail === 0,
                      );
                    }}
                    className={`${CAPSULE} shrink-0 px-3.5`}
                  >
                    <ArrowDownWideNarrow size={15} className="text-muted" /> {sort === "name" ? "Name" : "Last edited"} <ChevronDown size={13} className="text-muted" />
                  </button>
                )}
                <button type="button" title={`Open a project file (${systemKey("Ctrl+O")})`} onClick={() => void openProjectFile()} className={`${CAPSULE} shrink-0 px-3.5`}>
                  <FolderOpen size={15} className="text-muted" /> Open…
                </button>
                <Button
                  variant={fresh ? "secondary" : "primary"}
                  pill
                  data-new-project
                  aria-haspopup="menu"
                  title={`New project (${systemKey("Ctrl+N")})`}
                  onClick={(e) => {
                    const r = e.currentTarget.getBoundingClientRect();
                    showMenu(newProjectItems(), { x: r.right, y: r.bottom + 6, align: "end" }, "New project", e.detail === 0);
                  }}
                  className="h-[34px] shrink-0 gap-[7px] shadow-[inset_0_1px_0_rgb(255_255_255/.12),inset_0_0_0_1px_rgb(255_255_255/.1)]"
                >
                  <Plus size={15} /> New project
                </Button>
              </>
            )}
          </PageHeader>
          <div className="toast-room min-h-0 flex-1 overflow-y-auto pr-10 pb-24 pl-8">
            {page === "drafts" ? (
              <DraftsPage />
            ) : fresh && team ? (
              <TeamFirstRun team={team} />
            ) : firstRun ? (
              <>
                <FirstRun />
                <TemplatesSection title="Or start from a template" className="mx-auto mt-12 max-w-[748px]" />
                <DraftsSection title="Continue a CapCut draft" className="mx-auto mt-12 max-w-[748px]" />
              </>
            ) : projects === null ? (
              loadError ? (
                <Empty icon={<AlertCircle size={28} className="text-danger" />} title="Your projects couldn't be listed">
                  <span className="block">{loadError}</span>
                  <Button pill onClick={() => void refreshLibrary()} className="mt-4">
                    Try again
                  </Button>
                </Empty>
              ) : (
                <Skeleton />
              )
            ) : (
              <>
                {!searching && filter === "all" && !team && <LeftTeams projects={projects} />}
                {arriving.length > 0 && !searching && filter === "all" && !team && (
                  <section aria-label="On their way from your phone" className={`mb-7 ${CARD_GRID}`}>
                    {arriving.map((p) => (
                      <ArrivingCard key={p.id} p={p} />
                    ))}
                  </section>
                )}
                {found.length > 0 && (
                  <div ref={grid} role="listbox" aria-label="Projects" aria-multiselectable onKeyDown={onGridKey} className="flex flex-col gap-7">
                    {sections.map((section) => (
                      <section key={section.title ?? "all"} role="group" aria-label={section.title ?? undefined}>
                        {(section.title ?? (searching ? "Projects" : null)) && <h2 className="mb-3 text-[13px] font-semibold text-fg">{section.title ?? "Projects"}</h2>}
                        <div className={CARD_GRID}>
                          {section.items.map((p) => (
                            <ProjectCard
                              key={p.path}
                              p={p}
                              collection={[searching && p.team && !p.teamLeft && p.team.name, filter === "all" && collectionOf(p.collection)?.name].filter(Boolean).join(" · ") || undefined}
                              focusable={p.path === tabStop}
                              selected={selection.includes(p.path)}
                              menuOpen={menu?.target === p.path}
                              selecting={selection.length > 0}
                              onOpen={() => open(p)}
                              onToggle={(e) => toggle(p, e.shiftKey)}
                              onMenu={(at, keyboard) => openCardMenu(p, at, keyboard)}
                              onDragStart={(e) => startDrag(p, e)}
                            />
                          ))}
                        </div>
                      </section>
                    ))}
                  </div>
                )}
                {searching && <SaidResults query={query} said={said} hits={hits} projects={pool ?? projects} first={found.length === 0} />}
                {found.length === 0 && !searching && filter !== "all" && (
                  <Empty icon={<Folder size={28} className="text-muted" />} title={`No projects in ${place} yet`}>
                    <span className="block">Drag projects onto it from All projects, or start a new one here.</span>
                    <Button pill onClick={() => useLibrary.setState({ filter: "all" })} className="mt-4">
                      Show all projects
                    </Button>
                  </Empty>
                )}
                {searching && found.length === 0 && hits.length === 0 && !said.searching && said.query === query && (
                  <div className="flex flex-col items-center gap-2 pt-16 text-[13px] text-muted">
                    <span>Nothing matches “{query.trim()}”{filter === "all" ? "" : ` in ${place}`}.</span>
                    <Button variant="ghost" onClick={() => setQuery("")} className="text-accent! hover:text-accent!">
                      Clear search
                    </Button>
                  </div>
                )}
              </>
            )}
          </div>
            </>
          )}
          {selection.length > 0 && page === "projects" && <SelectionBar showMenu={showMenu} newCollection={setCreating} />}
          {fileDrag && (
            <div className="pointer-events-none absolute inset-0 z-10 flex items-center justify-center bg-black/45">
              <div className="overlay overlay-solid flex w-[320px] flex-col items-center gap-2 rounded-[20px] px-6 py-7 text-center">
                <Upload size={28} className="text-accent" />
                <div className="text-[15px] font-semibold text-fg">{page === "team" && team ? `Drop to add to ${team.name}` : "Drop to start a new project"}</div>
                <div className="text-[13px] text-muted">{page === "team" ? "Images, sounds, fonts and .cube filters. Teams don't share videos." : "It takes the format of the first video."}</div>
              </div>
            </div>
          )}
        </main>
        {page === "team" && <ItemPane />}
        {(page === "style" || (page === "team" && teamTab === "style" && !teamItem)) && chatOpen && <StyleChat />}
      </div>
      {menu && <Menu items={menu.items} at={menu.at} label={menu.label} keyboard={menu.keyboard} onClose={closeMenu} />}
      {drag && (
        <div className="pointer-events-none fixed z-[120] rounded-lg bg-raised px-2.5 py-1 text-[12px] font-medium text-fg shadow-lg shadow-black/50 ring-1 ring-white/10" style={{ left: drag.x + 12, top: drag.y + 10 }}>
          {drag.paths.length === 1 ? (projects?.find((p) => p.path === drag.paths[0])?.name ?? "Project") : `${drag.paths.length} projects`}
        </div>
      )}
    </div>
  );
}

/** Whether a team's Style is shown, which the AI can talk about beside it. */
const talksOfTeam = () => useLibrary.getState().page === "team" && useTeams.getState().tab === "style";

/**
 * Keeps the page right for whose things show: in a team, Team home stands in for Templates and Your style, and a
 * collection with nothing of theirs gives way to all projects.
 */
function usePageOfTeam(team: string | null) {
  const before = useRef(team);
  useEffect(() => {
    const switched = before.current !== team;
    // Signed out or removed, one did not choose to look at their own.
    const chose = !!teamOf(useTeams.getState().view, before.current);
    before.current = team;
    const { page } = useLibrary.getState();
    if (switched) useLibrary.setState({ filter: "all", selection: [] });
    if (team && (page === "templates" || page === "style")) {
      useTeams.setState({ tab: page, item: null });
      useLibrary.setState({ page: "team" });
    } else if (!team && page === "team") {
      const { tab } = useTeams.getState();
      useTeams.setState({ item: null });
      useLibrary.setState({ page: switched && chose && (tab === "templates" || tab === "style") ? tab : "projects" });
    } else if (switched) useTeams.setState({ item: null });
  }, [team]);
}

/** News that the person is no longer in a team, over their videos made for it. */
function LeftTeams({ projects }: { projects: LibraryProject[] }) {
  const left = useTeams((s) => s.left);
  if (left.length === 0) return null;
  const videos = projects.filter((p) => p.teamLeft && left.some((team) => team.id === p.team?.id));
  const names = left.map((team) => team.name).join(" and ");
  return (
    <div role="status" data-left-team className="mb-6 flex items-center gap-3.5 rounded-xl bg-white/[.045] px-4 py-3 shadow-[inset_0_0_0_1px_rgb(255_255_255/.06)]">
      <TeamMark name={left[0].name} className="size-7 rounded-[7px] text-[14px]" />
      <span className="flex min-w-0 flex-1 flex-col gap-0.5">
        <span className="text-[13px] font-semibold text-fg">{`You're no longer in ${ended(names)}`}</span>
        <span className="text-[13px] text-muted">
          {`Its logos, music and style are gone from here.${videos.length > 0 ? ` Your ${videos.length === 1 ? "video" : `${videos.length} videos`} made for it ${videos.length === 1 ? "is" : "are"} below and ${videos.length === 1 ? "works" : "work"} as before.` : ""}`}
        </span>
      </span>
      {videos.length > 0 && (
        <Button pill onClick={() => void makePersonal(videos).then(forgetLeft)} className="h-7 shrink-0 px-3 text-[12px]">
          {videos.length === 1 ? "Make it personal" : "Make them personal"}
        </Button>
      )}
      <IconButton label="Dismiss" round onClick={forgetLeft}>
        <X size={15} />
      </IconButton>
    </div>
  );
}

/** No video for the team yet: its templates to start from, or an empty one. */
function TeamFirstRun({ team }: { team: Team }) {
  const view = useTeams((s) => teamOf(s.view, team.id));
  const items = useTeams((s) => s.items[team.id]);
  const all = useTeamTemplates(team.id);
  const templates = items?.filter(({ item }) => item.kind === "template") ?? [];
  useEffect(() => void loadTeamItems(team.id), [team.id]);
  if (view && templates.length > 0)
    return (
      <div className="flex flex-col gap-5">
        <div className="flex items-end gap-4">
          <div className="flex min-w-0 flex-1 flex-col gap-1">
            <h2 className="text-[17px] font-semibold text-fg">{`Start your first ${team.name} video`}</h2>
            <p className="text-[13px] text-muted">Pick a template and put your videos in. Only you see them.</p>
          </div>
          <Button pill onClick={() => void pickVideosForNewProject()} className="h-[34px] shrink-0 px-4">
            <Film size={16} /> Open a video…
          </Button>
        </div>
        <TeamTemplates view={view} entries={templates.slice(0, 6)} templates={all} />
        {templates.length > 6 && (
          <button type="button" onClick={() => openTeamHome(team.id, "templates")} className="self-start text-[13px] font-medium text-accent hover:underline">
            {`Show all ${templates.length}`}
          </button>
        )}
      </div>
    );
  return (
    <div className="mx-auto flex max-w-[460px] flex-col items-center gap-5 pt-24 text-center">
      <TeamMark name={team.name} className="size-11 rounded-[11px] text-[20px]" />
      <div className="flex flex-col gap-1.5">
        <h2 className="text-[17px] font-semibold text-fg">{`No videos for ${team.name} yet`}</h2>
        <p className="text-[13px] text-muted">The ones you make here follow its style, and its logos and music are at hand. Only you see them.</p>
      </div>
      <div className="flex gap-2">
        <Button variant="primary" pill onClick={() => void pickVideosForNewProject()} className="h-[34px] px-4">
          <Film size={16} /> Open a video…
        </Button>
      </div>
    </div>
  );
}

/** The palette's key as it works on the home screen: the preset's, unless the home screen gives that key a job of its own. */
function useHomeKey() {
  const keys = useKeys();
  const key = keysOf("projects", keys)[0];
  return key && key !== "Ctrl+O" && key !== "Ctrl+N" ? key : "Ctrl+K";
}

/** CapCut's drafts on this computer, all of them, or how to add a folder of them. */
function DraftsPage() {
  const drafts = useCapCut((s) => s.drafts);
  if (drafts?.length === 0)
    return (
      <Empty icon={<Film size={28} className="text-muted" />} title="No CapCut drafts on this computer">
        <span className="block">Keep them elsewhere? Add their folder.</span>
        <Button pill onClick={() => void addDraftFolder()} className="mt-4">
          <FolderPlus size={15} /> Add a draft folder…
        </Button>
      </Empty>
    );
  return <DraftsSection page className="pt-1" />;
}

/**
 * What the search through speech could not cover: nothing transcribed yet, or which projects were
 * searched by name only. `inScope` limits the projects named to those shown.
 */
export function SpeechNote({ query, said, hits, projects, inScope, collection }: { query: string; said: SaidState; hits: number; projects: LibraryProject[]; inScope: (p: LibraryProject) => boolean; collection?: string }) {
  const result = said.result && said.query === query ? said.result : null;
  if (!result || said.searching) return null;
  const untranscribed = result.untranscribed.map((path) => projects.find((p) => p.path === path)).filter((p): p is LibraryProject => !!p && inScope(p));
  const note = (text: string) => (
    <p className="flex items-start gap-1.5 py-1 text-[12px] text-muted">
      <Info size={13} className="mt-px shrink-0" />
      {text}
    </p>
  );
  if (result.transcribed === 0) return note(`${collection ? `No project in ${collection}` : "None of your projects"} is transcribed yet, so only names were searched.`);
  return (
    <>
      {hits === 0 && <p className="py-1 text-[13px] text-muted">Nobody says “{query.trim()}” in {collection ? `the transcribed videos of ${collection}` : "your transcribed videos"}.</p>}
      {untranscribed.length > 0 &&
        note(
          untranscribed.length <= 2
            ? `${untranscribed.map((p) => p.name).join(" and ")} ${untranscribed.length === 1 ? "isn't" : "aren't"} transcribed, so only ${untranscribed.length === 1 ? "its name was" : "their names were"} searched.`
            : `${untranscribed.length} projects aren't transcribed, so only their names were searched.`,
        )}
    </>
  );
}

const NONE: NearbyProject[] = [];

type SaidState = { query: string; result: Said | null; searching: boolean };

/** Quotes of where the words were said, each opening its project at that moment. */
function SaidResults({ query, said, hits, projects, first }: { query: string; said: SaidState; hits: Said["hits"]; projects: LibraryProject[]; /** No project names above it. */ first: boolean }) {
  const filter = useLibrary((s) => s.filter);
  const collection = useLibrary((s) => s.collections.find((c) => c.id === s.filter)?.name);
  if (fold(query).replace(/\s+/g, "").length < 2) return null;
  return (
    <section aria-label="Said in your videos" className={first ? "pt-1" : "mt-8"}>
      <h2 className="mb-2 flex items-center gap-2 text-[13px] font-semibold text-fg">
        Said in your videos
        {said.searching && <Loader2 size={13} className="animate-spin text-muted" aria-label="Searching" />}
      </h2>
      <div className="flex flex-col gap-0.5">
        {hits.map((hit) => {
          const p = projects.find((x) => x.path === hit.path);
          if (!p) return null;
          return (
            <button
              key={`${hit.path}:${hit.startUs}`}
              type="button"
              onClick={() => openProject(p, hit.startUs)}
              title={`Open ${p.name} at ${formatLength(hit.startUs)}`}
              className="-mx-2 flex items-center gap-3 rounded-lg px-2 py-1.5 text-left transition-colors duration-[120ms] hover:bg-white/[.06]"
            >
              <span className="relative h-10 w-10 shrink-0 overflow-hidden rounded-md bg-stage">
                <Poster p={p} box={1} compact />
              </span>
              <span className="min-w-0 flex-1">
                <span className="flex items-baseline gap-2">
                  <span className="truncate text-[13px] font-medium text-fg">{p.name}</span>
                  <span className="tabular shrink-0 text-[12px] text-muted">{formatLength(hit.startUs)}</span>
                </span>
                <Quote hit={hit} />
              </span>
            </button>
          );
        })}
      </div>
      <SpeechNote query={query} said={said} hits={hits.length} projects={projects} inScope={(p) => filter === "all" || p.collection === filter} collection={collection} />
    </section>
  );
}

export function Quote({ hit }: { hit: Said["hits"][number] }) {
  return (
    <span className="block truncate text-[12px] text-muted">
      “{hit.before && "…"}
      {hit.before} <mark className="rounded-[3px] bg-accent/25 px-0.5 text-fg">{hit.text}</mark> {hit.after && quotedAfter(hit.after)}”
    </span>
  );
}

/** The shapes of cards while the list loads, so nothing jumps when it arrives. */
function Skeleton() {
  return (
    <div aria-busy aria-label="Loading projects" className={CARD_GRID}>
      {Array.from({ length: 6 }, (_, i) => (
        <div key={i}>
          <div className="w-full rounded-[10px] bg-white/[.04]" style={{ aspectRatio: CARD_BOX }} />
          <div className="mt-3.5 h-3 w-3/5 rounded bg-white/[.05]" />
          <div className="mt-2.5 h-2.5 w-2/5 rounded bg-white/[.04]" />
        </div>
      ))}
    </div>
  );
}

function Empty({ icon, title, children }: { icon: ReactNode; title: string; children: ReactNode }) {
  return (
    <div className="flex flex-col items-center gap-2 pt-24 text-center">
      {icon}
      <div className="text-[15px] font-semibold text-fg">{title}</div>
      <div className="max-w-[360px] text-[13px] text-muted">{children}</div>
    </div>
  );
}

/** No projects yet: a video or the intro to start with, AI to cut it, and the formats to start empty. */
function FirstRun() {
  return (
    <div className="mx-auto flex max-w-[748px] flex-col items-center gap-6 pt-20 text-center">
      <h2 className="text-[17px] font-semibold text-fg">Start your first video</h2>
      <div className="-mt-2 flex gap-2">
        <Button variant="primary" pill onClick={() => void pickVideosForNewProject()} className="h-[34px] px-4">
          <Film size={16} /> Open a video…
        </Button>
        <Button pill onClick={() => void startIntro()} className="h-[34px] px-4">
          Play the intro
        </Button>
      </div>
      <div className="flex flex-col items-center gap-2 text-[13px] text-muted">
        <p>
          Want AI to do the cutting?{" "}
          <button type="button" onClick={() => useSetup.getState().openSetup()} className="text-accent hover:underline">
            Get set up
          </button>{" "}
          or{" "}
          <button type="button" onClick={() => openSettings("ai", "agents")} className="text-accent hover:underline">
            connect an agent
          </button>
          .
        </p>
        <div className="flex items-center gap-1">
          Or start empty:
          {FORMATS.map((f) => (
            <Button key={f.label} variant="ghost" title={f.hint} onClick={() => newProject(f.width, f.height)} className="tabular h-7 px-2 text-[12px]">
              <FormatShape width={f.width} height={f.height} size={12} /> {f.label}
            </Button>
          ))}
        </div>
      </div>
    </div>
  );
}

/** What can be done with the selected projects at once. */
function SelectionBar({ showMenu, newCollection }: { showMenu: (items: MenuEntry[], at: MenuState["at"], label: string, keyboard: boolean) => void; newCollection: (paths: string[]) => void }) {
  const selection = useLibrary((s) => s.selection);
  const collections = useLibrary((s) => s.collections);
  const editing = useEditor((s) => !!s.aiRun && selection.includes(s.snap?.path ?? ""));
  return (
    <div role="toolbar" aria-label="Selected projects" className="overlay absolute bottom-4 left-1/2 z-10 flex h-11 -translate-x-1/2 items-center gap-1 rounded-full pl-4 pr-1.5 text-[13px] text-fg">
      <span className="tabular pr-2 font-medium">{selection.length} selected</span>
      <span className="h-5 w-px bg-white/[.12]" />
      <Button
        variant="ghost"
        pill
        aria-haspopup="menu"
        onClick={(e) => {
          const r = e.currentTarget.getBoundingClientRect();
          showMenu(
            [
              { label: "No collection", run: () => void moveToCollection(selection, null) },
              ...collections.map((c) => ({ label: c.name, run: () => void moveToCollection(selection, c.id) })),
              "separator" as const,
              { label: "New collection…", icon: <FolderPlus size={15} />, run: () => newCollection(selection) },
            ],
            { x: r.left, y: r.top - 6, above: true },
            "Move to collection",
            e.detail === 0,
          );
        }}
      >
        <FolderInput size={14} /> Move to collection <ChevronDown size={13} />
      </Button>
      <Button
        variant="ghost"
        pill
        disabled={editing}
        disabledReason={`The AI is editing the open project. Stop it first, then move it to the ${TRASH}.`}
        onClick={() => void trashProjects(selection)}
        className="text-danger! hover:text-danger!"
      >
        <Trash2 size={14} /> Move to {TRASH}
      </Button>
      <span className="h-5 w-px bg-white/[.12]" />
      <IconButton round label="Clear selection (Esc)" onClick={() => useLibrary.setState({ selection: [] })}>
        <X size={15} />
      </IconButton>
    </div>
  );
}

/**
 * Search, which opens the palette; All projects, Your style, CapCut drafts and the collections, where projects dragged
 * onto a collection move; at the foot the version or the update, Get set up, the intro, Settings and the account.
 */
function Sidebar({
  projects,
  team,
  drag,
  creating,
  setCreating,
  showMenu,
  paletteKey,
}: {
  /** Those of the team shown, or the personal ones. */
  projects: LibraryProject[] | null;
  team: Team | null;
  drag: { over: string | null } | null;
  /** Projects waiting for a new collection, or null; an empty list is a new collection from the sidebar. */
  creating: string[] | null;
  setCreating: (paths: string[] | null) => void;
  showMenu: (items: MenuEntry[], at: MenuState["at"], label: string, keyboard: boolean) => void;
  paletteKey: string;
}) {
  const every = useLibrary((s) => s.projects);
  const collections = useLibrary((s) => s.collections);
  const filter = useLibrary((s) => s.filter);
  const teams = useTeams(hasTeams);
  const waiting = useTeams(waitingProposals(team?.id));
  // One that holds only what is not shown now would read as empty.
  const elsewhere = (id: string) => teams && filter !== id && !!every?.some((p) => p.collection === id) && !projects?.some((p) => p.collection === id);
  const empty = onlyPristine(projects, useEditor((s) => s.snap));
  const [renaming, setRenaming] = useState<string | null>(null);
  const count = (id: string) => projects?.filter((p) => p.collection === id).length ?? 0;
  const page = useLibrary((s) => s.page);
  const suggestions = useStyle((s) => s.view?.suggestions.length ?? 0);
  const left = useSetup((s) => stepsLeft(s.states));
  const done = useSetup((s) => SETUP_STEPS.filter((step) => s.states[step] === "done").length);
  const drafts = useCapCut((s) => s.drafts?.length ?? 0);
  const pick = (id: string) => {
    const narrowsSearch = id !== "all" && id !== filter;
    useLibrary.setState({ filter: id, page: "projects", selection: [], ...(!narrowsSearch && { handoffQuery: "" }) });
  };
  useEffect(() => void findDrafts(), []);

  const rowKeys = (e: KeyboardEvent<HTMLElement>) => {
    if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
    e.preventDefault();
    const rows = [...(e.currentTarget.closest("nav")?.querySelectorAll<HTMLElement>("[data-row]") ?? [])];
    rows[rows.indexOf(e.currentTarget) + (e.key === "ArrowDown" ? 1 : -1)]?.focus();
  };
  const collectionMenu = (c: Collection, at: { x: number; y: number }, keyboard: boolean) =>
    showMenu(
      [
        { label: "Rename", icon: <Pencil size={15} />, keys: "F2", run: () => setRenaming(c.id) },
        { label: "Delete collection", icon: <Trash2 size={15} />, danger: true, run: () => void deleteCollection(c.id) },
      ],
      at,
      c.name,
      keyboard,
    );

  return (
    <div className="pane flex w-[226px] shrink-0 flex-col outline-white/[.05]">
      <div className="flex shrink-0 flex-col gap-2 px-2 pt-2.5">
        <HomeTeamSwitcher
          more={[
            ...(team ? [{ label: "Manage team…", icon: <Users size={15} />, run: () => openTeamHome(team.id, "people") }] : []),
            { label: "New team…", icon: <Plus size={15} />, run: openNewTeam },
          ]}
        />
        <button
          type="button"
          data-search
          aria-haspopup="dialog"
          aria-label="Search projects, actions and settings"
          onClick={() => openPalette()}
          className="flex h-8 w-full items-center gap-2 rounded-lg border border-white/[.07] bg-white/[.043] pr-2 pl-2.5 text-left text-[13px] transition-colors duration-[120ms] ease-out hover:bg-white/[.07]"
        >
          <Search size={14} className="shrink-0 text-muted" />
          <span className="flex-1 text-subtle">Search</span>
          <kbd className="flex h-[18px] shrink-0 items-center rounded-[4px] bg-white/[.07] px-[5px] font-sans text-[11px] font-medium text-muted">{keyLabel(paletteKey)}</kbd>
        </button>
      </div>
      <nav aria-label="Collections" className="flex min-h-0 flex-1 flex-col">
        <div data-sidebar-list className="flex min-h-0 flex-1 flex-col gap-0.5 overflow-y-auto px-2 pt-3 pb-2">
          <Row icon={<LayoutGrid size={16} />} label="All projects" count={empty ? 0 : projects?.length} on={page === "projects" && filter === "all"} onClick={() => pick("all")} onKeyDown={rowKeys} />
          {team ? (
            <Row
              icon={<House size={16} />}
              label="Team home"
              count={waiting || undefined}
              countLabel={waiting === 1 ? "1 suggested change waits" : `${waiting} suggested changes wait`}
              on={page === "team"}
              onClick={() => openTeamHome(team.id, waiting > 0 && page !== "team" ? "style" : "everything")}
              onKeyDown={rowKeys}
            />
          ) : (
            <>
              <Row icon={<LayoutTemplate size={16} />} label="Templates" count={undefined} on={page === "templates"} onClick={() => useLibrary.setState({ page: "templates", selection: [] })} onKeyDown={rowKeys} />
              <Row
                icon={<SwatchBook size={16} />}
                label="Your style"
                count={suggestions || undefined}
                countLabel={suggestions === 1 ? "1 suggestion" : `${suggestions} suggestions`}
                on={page === "style"}
                onClick={() => useLibrary.setState({ page: "style", selection: [] })}
                onKeyDown={rowKeys}
              />
            </>
          )}
          <Row icon={<Film size={16} />} label="CapCut drafts" count={drafts || undefined} on={page === "drafts"} onClick={() => useLibrary.setState({ page: "drafts", selection: [] })} onKeyDown={rowKeys} />
          <div className="flex h-[30px] shrink-0 items-center justify-between pt-3 pr-[5px] pl-2.5">
            <h2 className="text-[12px] font-semibold text-muted">Collections</h2>
            <button
              type="button"
              aria-label="New collection"
              title="New collection"
              onClick={() => setCreating([])}
              className="-my-[3px] flex h-6 w-6 items-center justify-center rounded-md text-muted transition-colors duration-[120ms] ease-out hover:bg-white/[.08] hover:text-fg"
            >
              <Plus size={14} />
            </button>
          </div>
          {collections.filter((c) => !elsewhere(c.id)).map((c) =>
            renaming === c.id ? (
              <NameField
                key={c.id}
                initial={c.name}
                label="Collection name"
                onDone={(name) => {
                  setRenaming(null);
                  if (name !== null) void renameCollection(c.id, name);
                }}
              />
            ) : (
              <Row
                key={c.id}
                drop={c.id}
                dropping={!!drag}
                over={drag?.over === c.id}
                icon={<Folder size={16} />}
                label={c.name}
                count={count(c.id)}
                on={page === "projects" && filter === c.id}
                onClick={() => pick(c.id)}
                onKeyDown={(e) => {
                  if (e.key === "F2") {
                    e.preventDefault();
                    setRenaming(c.id);
                  } else if (e.key === "ContextMenu" || (e.shiftKey && e.key === "F10")) {
                    e.preventDefault();
                    const r = e.currentTarget.getBoundingClientRect();
                    collectionMenu(c, { x: r.left + 12, y: r.bottom }, true);
                  } else rowKeys(e);
                }}
                onContextMenu={(at) => collectionMenu(c, at, false)}
              />
            ),
          )}
          {creating !== null ? (
            <NameField
              initial=""
              label="New collection name"
              onDone={async (name) => {
                const paths = creating;
                setCreating(null);
                if (name === null) return;
                const created = await createCollection(name, paths);
                if (!created) return;
                if (paths.length === 0) pick(created.id);
                else useEditor.getState().toast({ kind: "success", text: paths.length === 1 ? `Moved the project to ${created.name}.` : `Moved ${paths.length} projects to ${created.name}.` });
              }}
            />
          ) : (
            collections.length === 0 && (
              <button
                type="button"
                data-row
                onKeyDown={rowKeys}
                onClick={() => setCreating([])}
                className="flex h-8 items-center gap-2.5 rounded-lg px-2.5 text-left text-[13px] font-medium text-muted transition-colors duration-[120ms] hover:bg-white/[.05] hover:text-fg"
              >
                <FolderPlus size={16} /> New collection
              </button>
            )
          )}
        </div>
        <div className="flex shrink-0 flex-col gap-0.5 px-2 pb-2.5">
          <VersionRow showMenu={showMenu} />
          <div aria-hidden className="h-px shrink-0 bg-white/[.06]" />
          <Row
            icon={<ListChecks size={16} />}
            label="Get set up"
            end={left > 0 ? <span className="tabular shrink-0 text-[12px] font-medium text-muted" aria-label={left === 1 ? "1 step left" : `${left} steps left`}>{`${done} of ${SETUP_STEPS.length}`}</span> : undefined}
            on={false}
            onClick={() => useSetup.getState().openSetup()}
            onKeyDown={rowKeys}
          />
          <Row icon={<Clapperboard size={16} />} label="Play the intro again" on={false} onClick={() => void startIntro()} onKeyDown={rowKeys} />
          <Row
            icon={<Settings size={16} />}
            label="Settings"
            end={<span className="shrink-0 text-[12px] font-medium text-muted">{keyLabel("Ctrl+,")}</span>}
            on={false}
            onClick={() => openSettings()}
            onKeyDown={rowKeys}
          />
          <AccountRow onKeyDown={rowKeys} />
        </div>
      </nav>
    </div>
  );
}

/** Who is signed in and when Your style last synced, or Sign in; it opens Settings › Account. */
function AccountRow({ onKeyDown }: { onKeyDown: (e: KeyboardEvent<HTMLButtonElement>) => void }) {
  const status = useAccount((s) => s.status);
  const sync = useAccount((s) => s.sync);
  const synced = useSyncedLabel(sync?.syncedMs ?? null);
  const phone = phonesHere(useNearby((s) => s.status))[0];
  if (!status) return null;
  const signedIn = status.state === "signedIn" ? status : null;
  const line = !signedIn ? "Nuzky account" : phone ? `${phone.name} connected` : !sync || sync.syncing ? "Syncing…" : sync.error ? "Couldn't sync" : (synced ?? "Not synced yet");
  return (
    <button
      type="button"
      data-row
      data-account
      onClick={() => openSettings("account")}
      onKeyDown={onKeyDown}
      className="flex h-11 shrink-0 items-center gap-2.5 rounded-lg bg-white/[.025] px-2.5 text-left transition-colors duration-[120ms] ease-out hover:bg-white/[.06]"
    >
      <Avatar status={status} className="size-6 text-[11px]" />
      <span className="flex min-w-0 flex-1 flex-col">
        <span className="truncate text-[12px] leading-[15px] font-medium text-fg" title={signedIn?.email}>
          {signedIn ? signedIn.email : "Sign in"}
        </span>
        <span className="truncate text-[11px] leading-[14px] text-muted">{line}</span>
      </span>
      <ChevronRight size={14} className="shrink-0 text-muted" />
    </button>
  );
}

function Row({
  icon,
  label,
  count,
  countLabel,
  end,
  on,
  onClick,
  onKeyDown,
  onContextMenu,
  drop,
  dropping = false,
  over = false,
}: {
  icon: ReactNode;
  label: string;
  count?: number;
  /** Says what the count is; such a count is news, in accent. */
  countLabel?: string;
  /** In place of a count, such as a key. */
  end?: ReactNode;
  on: boolean;
  onClick: () => void;
  onKeyDown: (e: KeyboardEvent<HTMLButtonElement>) => void;
  onContextMenu?: (at: { x: number; y: number }) => void;
  drop?: string;
  dropping?: boolean;
  over?: boolean;
}) {
  return (
    <button
      type="button"
      data-row
      data-drop={drop}
      aria-current={on ? "page" : undefined}
      onClick={onClick}
      onKeyDown={onKeyDown}
      onContextMenu={
        onContextMenu &&
        ((e) => {
          e.preventDefault();
          onContextMenu({ x: e.clientX, y: e.clientY });
        })
      }
      className={`flex h-8 shrink-0 items-center gap-2.5 rounded-lg px-2.5 text-left text-[13px] transition-colors duration-[120ms] ease-out ${
        over ? "bg-accent/20 font-medium text-fg outline outline-1 -outline-offset-1 outline-accent" : on ? "bg-white/[.1] font-semibold text-fg" : dropping ? "font-medium text-fg hover:bg-white/[.05]" : "font-medium text-fg/[.87] hover:bg-white/[.05]"
      }`}
    >
      <span className={`shrink-0 ${over ? "text-accent" : on ? "text-fg" : "text-fg/80"}`}>{icon}</span>
      <span className="min-w-0 flex-1 truncate">{label}</span>
      {end}
      {count !== undefined &&
        (countLabel ? (
          <span className="tabular shrink-0 text-[12px] font-medium text-accent" aria-label={countLabel} title={countLabel}>
            {count}
          </span>
        ) : (
          <span className="tabular shrink-0 text-[12px] font-medium text-muted">{count}</span>
        ))}
    </button>
  );
}

/** A name typed in place: Enter saves, Esc or an empty name cancels. */
function NameField({ initial, label, onDone }: { initial: string; label: string; onDone: (name: string | null) => void }) {
  const [draft, setDraft] = useState(initial);
  const done = useRef(false);
  const finish = (save: boolean) => {
    if (done.current) return;
    done.current = true;
    onDone(save && draft.trim() ? draft.trim() : null);
  };
  return (
    <div className="flex h-8 shrink-0 items-center gap-2.5 rounded-lg bg-white/[.05] px-2.5">
      <Folder size={16} className="shrink-0 text-fg" />
      <input
        autoFocus
        aria-label={label}
        placeholder="Collection name"
        value={draft}
        maxLength={60}
        onFocus={(e) => e.currentTarget.select()}
        onChange={(e) => setDraft(e.target.value)}
        onBlur={() => finish(true)}
        onKeyDown={(e) => {
          e.stopPropagation();
          if (e.key === "Enter") finish(true);
          if (e.key === "Escape") finish(false);
        }}
        className="min-w-0 flex-1 bg-transparent text-[13px] text-fg outline-none placeholder:text-muted"
      />
    </div>
  );
}

