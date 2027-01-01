import { useEffect, useMemo, useRef, useState, type KeyboardEvent, type MouseEvent, type ReactNode } from "react";
import { ChevronRight, FolderOpen, LayoutGrid, Loader2, Lock, Search, Sparkles, TriangleAlert, Upload } from "lucide-react";
import {
  blocked,
  fold,
  matches,
  newProject,
  openProject,
  openProjectFile,
  pickVideosForNewProject,
  refreshLibrary,
  resolveSwitch,
  showEditor,
  showHome,
  useLibrary,
  useSaidSearch,
  unreadable,
  unreadableLabel,
} from "../../lib/library";
import { loadPlugins, openPlugin, plainDetail, usePlugins } from "../../lib/plugins";
import { FORMATS, formatLabel } from "../../lib/presets";
import { findClip, useEditor } from "../../lib/store";
import { formatLength, whenLabel } from "../../lib/time";
import { listedIn, teamsOffered, useTeams } from "../../lib/teams";
import type { LibraryProject, Project, SaidHit } from "../../lib/types";
import { PluginMark } from "../panel/PluginsTab";
import { Button, trapTab } from "../ui";
import { FormatShape } from "../FormatShape";
import { Quote, SpeechNote } from "./Home";
import { Poster } from "./Poster";
import { SwitchChoice } from "./SwitchConfirm";
import { actionOf, chordsOf, keysOf, useKeys } from "../../lib/keys";
import { findCommands, paletteCommands, type Command, type Section } from "../../lib/commands";
import { withPeriod } from "../../lib/tools";
import { PANE_ICONS, findSettings, type SettingFound } from "../../lib/settingsIndex";
import { PANE_TITLES, openSettings } from "../../lib/settings";
import { agentName, anyAgent, askAgent, loadAgents, sendBlocked, useAgent } from "../../lib/agent";
import { usePalette } from "../../lib/palette";
import { shapeName } from "../../lib/shapes";
import { graphicName } from "../../lib/graphics";
import { AgentMark } from "../ai/AgentMark";

const RECENT = 5;
const FOUND = 6;
const SAID = 6;
const ACTIONS_SHOWN = 8;
const SETTINGS_SHOWN = 4;

type Option = {
  id: string;
  run: () => void;
  node: (active: boolean) => ReactNode;
  disabled?: string | null;
  /** Its row says why it is off, so Enter points at that instead of a toast. */
  saysWhy?: boolean;
};

type Group = { title: string; options: Option[]; /** The group's name for screen readers and tests, where the title names a clip. */ label?: string };

function Thumb({ p }: { p: LibraryProject }) {
  return (
    <span className="relative size-[26px] shrink-0 overflow-hidden rounded-[7px] bg-stage outline outline-1 -outline-offset-1 outline-white/[.06]">
      <Poster p={p} box={1} compact />
    </span>
  );
}

/** An icon in its small square, as every row of the palette leads with. */
function Tile({ children, accent = false }: { children: ReactNode; accent?: boolean }) {
  return <span className={`flex size-[26px] shrink-0 items-center justify-center rounded-[7px] ${accent ? "bg-accent/[.16] text-accent" : "bg-white/[.05] text-fg/[.94]"}`}>{children}</span>;
}

const MAC = navigator.userAgent.includes("Mac");
const GLYPHS: Record<string, string> = MAC ? { Ctrl: "⌘", Alt: "⌥", Shift: "⇧", Enter: "↵" } : { Enter: "↵" };

function Key({ chord }: { chord: string }) {
  const parts = chord.split(/\+(?!$)/);
  const text = parts.map((p) => GLYPHS[p] ?? (p === "Esc" ? "esc" : p === "-" ? "\u2212" : p === "=" && parts.length > 1 ? "+" : p)).join(" ");
  return <kbd className={`flex h-[22px] shrink-0 items-center rounded-md bg-white/[.07] px-[7px] font-sans text-[11px] font-medium ${text === "esc" ? "text-muted" : "text-fg/80"}`}>{text}</kbd>;
}

/** What a row says about a project: where it is and its shape, or why it cannot open. */
function detail(p: LibraryProject, collection: string | undefined): ReactNode {
  if (p.state === "busy")
    return (
      <>
        <Lock size={12} className="shrink-0" /> In use elsewhere
      </>
    );
  if (unreadable(p))
    return (
      <>
        {p.state === "broken" && <TriangleAlert size={12} className="shrink-0 text-danger" />} {unreadableLabel(p)}
      </>
    );
  if (p.state === "missing")
    return (
      <>
        <TriangleAlert size={12} className="shrink-0 text-warn" /> {p.missing} {p.missing === 1 ? "file" : "files"} missing
      </>
    );
  const parts = [p.team && !p.teamLeft && p.team.name, collection, formatLabel(p.width, p.height), p.state === "empty" ? "Empty" : formatLength(p.durationUs), p.timelines > 1 && `${p.timelines} timelines`].filter(Boolean);
  return <span className="tabular">{parts.join(" · ")}</span>;
}

/**
 * One line: the icon, the name and after it in `muted` where it lives or what it does, then its key.
 * `off`: it cannot run now, and the detail says why, so only the rest dims; `nudged` lights the reason up after Enter.
 */
function Row({ active, icon, title, sub, end, keys, off, nudged }: { active: boolean; icon: ReactNode; title: ReactNode; sub?: ReactNode; end?: ReactNode; keys?: string; off?: boolean; nudged?: boolean }) {
  const dim = off ? "opacity-60" : "";
  return (
    <div className={`flex h-10 items-center gap-3 rounded-lg px-2.5 ${active ? "bg-white/[.08]" : ""}`}>
      <span className={`flex shrink-0 ${dim}`}>{icon}</span>
      <div className="flex min-w-0 flex-1 items-center gap-3">
        <span className={`max-w-[65%] shrink-0 truncate text-[14px] font-medium text-fg ${dim}`}>{title}</span>
        {sub && (
          <span className={`min-w-0 truncate text-[13px] [&>svg]:mr-0.5 [&>svg]:inline [&>svg]:align-[-1px] transition-colors duration-300 ease-out ${nudged ? "text-fg" : active ? "text-muted" : "text-tertiary"}`} data-nudged={nudged || undefined}>
            {sub}
          </span>
        )}
      </div>
      {end && <div className={`flex shrink-0 items-center gap-0.5 text-[12px] ${active ? "text-muted" : "text-tertiary"} ${dim}`}>{end}</div>}
      {keys && (
        <span className={active && !off ? "sr-only" : `flex shrink-0 ${dim}`}>
          <Key chord={keys} />
        </span>
      )}
      {active && !off && (
        <span aria-hidden className="flex">
          <Key chord="Enter" />
        </span>
      )}
    </div>
  );
}

/** A clip's name as the inspector's header gives it. */
function clipName(project: Project, id: string): string | null {
  const found = findClip(project, id);
  if (!found) return null;
  const c = found.clip.content;
  if (c.type === "text") return c.text.trim().split("\n")[0] || "Text";
  if (c.type === "shape") return shapeName(c.kind);
  if (c.type === "graphic") return graphicName(c.scene);
  if (c.type === "adjustment") return "Adjustment layer";
  return project.assets.find((a) => a.id === c.assetId)?.name ?? "Missing media";
}

/**
 * The palette, over the editor and the home screen (Ctrl+K): the open project, the recent ones and new projects in
 * each format; typed, the actions by where they live, plugins, projects, settings and what was said, then Ask the AI.
 * The keyboard stays in the search field: ↑/↓ move, Enter opens or runs, Ctrl+Enter asks, Esc closes.
 */
export function Launcher() {
  const projects = useLibrary((s) => s.projects);
  const collections = useLibrary((s) => s.collections);
  const pending = useLibrary((s) => s.pendingSwitch);
  const snap = useEditor((s) => s.snap);
  const home = useEditor((s) => s.view === "home");
  const aiRun = useEditor((s) => s.aiRun);
  const selection = useEditor((s) => s.selection);
  const agent = useAgent((s) => s.agent);
  const [query, setQuery] = useState(() => usePalette.getState().initial);
  const searching = query.trim().length > 0;
  const [everywhere, setEverywhere] = useState(false);
  const shownCollection = useLibrary((s) => (s.page === "projects" ? s.collections.find((c) => c.id === s.filter) : undefined));
  const scope = home && searching && !everywhere ? shownCollection : undefined;
  const said = useSaidSearch(query, scope?.id ?? null);
  const [active, setActive] = useState(0);
  const [nudged, setNudged] = useState<string | null>(null);
  useEffect(() => {
    if (!nudged) return;
    const timer = window.setTimeout(() => setNudged(null), 700);
    return () => window.clearTimeout(timer);
  }, [nudged]);
  const shownTeam = useTeams((s) => s.shown);
  const input = useRef<HTMLInputElement>(null);
  const list = useRef<HTMLDivElement>(null);

  const plugins = usePlugins((s) => s.list);
  // Rows name the keys as they are now.
  const keys = useKeys();
  useEffect(() => {
    usePalette.setState({ initial: "" });
    if (useAgent.getState().agents === null) void loadAgents();
    void refreshLibrary();
    void loadPlugins();
    const back = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    return () => back?.focus();
  }, []);
  // Back in the field once the question about the agent's changes is answered; a letter typed to open it stays typed.
  useEffect(() => {
    if (pending) return;
    const field = input.current;
    field?.focus();
    field?.setSelectionRange(field.value.length, field.value.length);
  }, [pending]);

  const close = () => (pending ? void resolveSwitch("cancel") : useEditor.setState({ launcherOpen: false }));
  const collectionName = (p: LibraryProject) => collections.find((c) => c.id === p.collection)?.name;
  const currentProject = projects?.find((p) => p.path === snap?.path);
  const recent = useMemo(() => (projects ?? []).filter((p) => p.path !== snap?.path).slice(0, RECENT), [projects, snap?.path]);
  const matching = useMemo(() => (searching ? (projects ?? []).filter((p) => matches(p, query, collections)) : []), [projects, query, collections, searching]);
  const inScope = (p: LibraryProject) => !scope || p.collection === scope.id;
  const foundAll = matching.filter(inScope);
  const found = foundAll.slice(0, FOUND);
  const hits = said.result && said.query === query ? said.result.hits.slice(0, SAID) : [];

  const projectOption = (p: LibraryProject, end?: ReactNode): Option => ({
    id: `p:${p.path}`,
    disabled: blocked(p),
    run: () => openProject(p),
    node: (on) => <Row active={on} icon={<Thumb p={p} />} title={p.name} sub={detail(p, scope ? undefined : collectionName(p))} end={end ?? whenLabel(p.modifiedMs)} off={!!blocked(p)} />,
  });
  const hitOption = (hit: SaidHit): Option | null => {
    const p = projects?.find((x) => x.path === hit.path);
    if (!p) return null;
    return {
      id: `s:${hit.path}:${hit.startUs}`,
      disabled: blocked(p),
      run: () => openProject(p, hit.startUs),
      node: (on) => <Row active={on} icon={<Thumb p={p} />} title={p.name} sub={<Quote hit={hit} />} end={<span className="tabular">{formatLength(hit.startUs)}</span>} off={!!blocked(p)} />,
    };
  };
  const linkOption = (id: string, label: string, run: () => void, count?: number): Option => ({
    id,
    run,
    node: (on) => (
      <Row
        active={on}
        icon={
          <Tile>
            <LayoutGrid size={14} />
          </Tile>
        }
        title={label}
        end={
          <>
            {count !== undefined && <span className="tabular pr-1">{count}</span>}
            <ChevronRight size={14} />
          </>
        }
      />
    ),
  });
  const allOption = linkOption(
    "all",
    "All projects",
    () => {
      useLibrary.setState({ page: "projects", filter: "all", selection: [], handoffQuery: "" });
      showHome();
    },
    projects?.filter((p) => listedIn(p, shownTeam)).length,
  );

  const allFound = foundAll.length;
  const allHits = said.result && said.query === query ? said.result.hits.length : 0;
  const showsMore = allFound > FOUND || allHits > SAID || (home && allFound + allHits > 0);
  const moreOption = linkOption("more", "Show all results", () => {
    useLibrary.setState({ handoffQuery: query, filter: scope?.id ?? "all", page: "projects", selection: [] });
    showHome();
  });
  const everywhereOption = linkOption(
    "everywhere",
    "Search all projects",
    () => {
      setEverywhere(true);
      setActive(0);
      input.current?.focus();
    },
    matching.length || undefined,
  );
  // A plugin works on the open project, so it opens in the editor.
  const pluginOptions: Option[] =
    searching && snap
      ? (plugins ?? [])
          .filter((p) => fold(p.name).includes(fold(query.trim())))
          .map((p) => ({
            id: `plugin:${p.id}`,
            run: () => {
              useEditor.setState({ launcherOpen: false });
              openPlugin(p.id);
              showEditor();
            },
            node: (on: boolean) => <Row active={on} icon={<PluginMark plugin={p} size={28} />} title={p.name} sub={p.error ? `Can’t load: ${plainDetail(p.error)}` : p.description} end="Plugin" />,
          }))
      : [];
  const overHome = home || !snap;
  const commands = useMemo(() => findCommands(query, paletteCommands(overHome)).slice(0, ACTIONS_SHOWN), [query, overHome]);
  const commandOption = (command: Command): Option => {
    const why = command.why();
    const key = command.key && keysOf(command.key, keys)[0];
    const id = `action:${command.id}`;
    return {
      id,
      disabled: why,
      saysWhy: true,
      run: () => {
        useEditor.setState({ launcherOpen: false });
        // Once the palette has given the keyboard back, so a control it moves to keeps it.
        requestAnimationFrame(command.run);
      },
      node: (on) => (
        <Row
          active={on}
          icon={
            <Tile>
              <command.icon size={14} />
            </Tile>
          }
          title={command.label}
          sub={why ?? command.detail}
          keys={key || undefined}
          off={!!why}
          nudged={nudged === id}
        />
      ),
    };
  };
  const selected = snap && selection.length > 0 ? (selection.length === 1 ? clipName(snap.project, selection[0]) : `${selection.length} clips`) : null;
  const sectionTitle = (section: Section) => (section === "Selected clip" && selected ? `${selection.length === 1 ? "Selected clip" : "Selected"} · ${selected}` : section);
  const sections: Section[] = [...new Set(commands.map((c) => c.command.section))];
  const actionGroups: Group[] = sections.map((section) => ({
    title: sectionTitle(section),
    label: section,
    options: commands.filter((c) => c.command.section === section).map((c) => commandOption(c.command)),
  }));

  const settingOption = (r: SettingFound): Option => {
    const Icon = PANE_ICONS[r.pane];
    return {
      id: `setting:${r.target}:${r.label}`,
      run: () => {
        useEditor.setState({ launcherOpen: false });
        openSettings(r.pane, r.target);
      },
      node: (on) => (
        <Row
          active={on}
          icon={
            <Tile>
              <Icon size={14} />
            </Tile>
          }
          title={r.label}
          sub={`Settings · ${PANE_TITLES[r.pane]}`}
          keys={r.keys?.[0]}
        />
      ),
    };
  };
  const keysAsked = /\b(keys?|shortcuts?|hotkeys?|zkratk|klaves)/.test(fold(query));
  const teams = useTeams(teamsOffered);
  const settings = searching ? findSettings(query).filter((r) => (keysAsked || !r.target.startsWith("key:")) && (teams || r.target !== "teams")).slice(0, SETTINGS_SHOWN) : [];

  const named = anyAgent();
  const name = named ? agentName(agent).replace(/ Code$/, "") : "AI";
  const askWhy = snap ? null : "Open a project first.";
  const whyAsk = () => {
    const why = sendBlocked();
    return why && withPeriod(why);
  };
  const askOption: Option = {
    id: "ask",
    disabled: askWhy,
    saysWhy: true,
    run: () => void askAgent(query.trim()),
    node: (on) => (
      <Row
        active={on}
        icon={
          named ? (
            <AgentMark agent={agent} size={20} />
          ) : (
            <Tile accent>
              <Sparkles size={14} />
            </Tile>
          )
        }
        title={`Ask ${name}: “${query.trim()}”`}
        sub={askWhy ?? (snap && named ? whyAsk() : null) ?? undefined}
        keys="Ctrl+Enter"
        off={!!askWhy}
        nudged={nudged === "ask"}
      />
    ),
  };

  // A project whose name was typed goes before actions found only through a typo.
  const actionsFirst = matching.length === 0 || commands[0]?.exact;
  const otherFound = commands.length > 0 || settings.length > 0;
  const projectsTitle = scope ? `Projects in ${scope.name}` : "Projects";
  const saidTitle = scope ? `Said in ${scope.name}` : "Said in your videos";
  const widensAfterSaid = found.length === 0 && hits.length > 0;
  const widen = scope ? [everywhereOption] : [];
  const saidShown = !otherFound || hits.length > 0 || allFound > FOUND;
  const projectGroups: Group[] =
    found.length || (scope && !widensAfterSaid) || !otherFound
      ? [{ title: projectsTitle, options: [...found.map((p) => projectOption(p)), ...(showsMore && !saidShown ? [moreOption] : []), ...(widensAfterSaid ? [] : widen)] }]
      : [];
  const projectsLast = matching.length === 0 && otherFound;
  const groups: Group[] = searching
    ? [
        ...(actionsFirst ? actionGroups : []),
        ...(pluginOptions.length ? [{ title: "Plugins", options: pluginOptions }] : []),
        ...(projectsLast ? [] : projectGroups),
        ...(actionsFirst ? [] : actionGroups),
        ...(settings.length ? [{ title: "Settings", options: settings.map(settingOption) }] : []),
        ...(projectsLast ? projectGroups : []),
        ...(saidShown ? [{ title: saidTitle, options: [...hits.map(hitOption).filter((o): o is Option => !!o), ...(showsMore ? [moreOption] : []), ...(widensAfterSaid ? widen : [])] }] : []),
        { title: "", label: "Ask", options: [askOption] },
      ]
    : [
        ...(currentProject
          ? [
              {
                title: "Continue",
                options: [
                  {
                    id: "continue",
                    run: () => showEditor(),
                    node: (on: boolean) => (
                      <Row
                        active={on}
                        icon={<Thumb p={currentProject} />}
                        title={currentProject.name}
                        sub={
                          aiRun ? (
                            <>
                              <Sparkles size={12} className="shrink-0 text-accent" /> AI is editing · {aiRun}
                            </>
                          ) : (
                            detail(currentProject, collectionName(currentProject))
                          )
                        }
                        end="Open now"
                      />
                    ),
                  },
                ],
              },
            ]
          : []),
        { title: "Recent", options: [...recent.map((p) => projectOption(p)), allOption] },
      ];
  const options = groups.flatMap((g) => g.options);
  const at = Math.min(active, Math.max(0, options.length - 1));

  // The first result is where Enter goes, as in Spotlight.
  useEffect(() => setActive(0), [query]);
  useEffect(() => {
    list.current?.querySelector(`[data-option="${at}"]`)?.scrollIntoView({ block: "nearest" });
  }, [at]);

  const choose = (option: Option | undefined) => {
    if (!option) return;
    if (option.disabled && option.saysWhy) return setNudged(option.id);
    if (option.disabled) return useEditor.getState().toast({ kind: "info", text: option.disabled });
    option.run();
  };
  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    e.stopPropagation();
    trapTab(e);
    if (e.key === "Escape") {
      e.preventDefault();
      close();
    } else if (pending) {
      return;
    } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      if (options.length > 0) setActive((at + (e.key === "ArrowDown" ? 1 : -1) + options.length) % options.length);
    } else if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) {
      e.preventDefault();
      if (searching) choose(askOption);
    } else if (e.key === "Enter" && e.target === input.current) {
      e.preventDefault();
      choose(options[at]);
    } else if ((e.target !== input.current || e.ctrlKey || e.metaKey || e.altKey) && actionOf(chordsOf(e.nativeEvent)) === "projects") {
      e.preventDefault();
      close();
    }
  };

  const keepFocusInField = (e: MouseEvent) => e.target !== input.current && e.preventDefault();
  let index = 0;
  const option = (option: Option, i: number) => (
    <div
      key={option.id}
      id={`launcher-option-${i}`}
      data-option={i}
      role="option"
      // While the question about an AI run is open, Enter answers it, so no row looks chosen.
      aria-selected={i === at && !pending}
      aria-disabled={option.disabled ? true : undefined}
      title={(!option.saysWhy && option.disabled) || undefined}
      onPointerMove={() => i !== at && setActive(i)}
      onClick={() => choose(option)}
    >
      {option.node(i === at && !pending)}
    </div>
  );
  const ask = groups.find((g) => g.label === "Ask");
  return (
    <div data-exit className="fixed inset-0 z-[80]" onKeyDown={onKeyDown}>
      <div className="scrim-in absolute inset-0 bg-black/50" onPointerDown={close} />
      <div className="pointer-events-none absolute inset-x-0 top-[min(120px,14vh)] flex justify-center px-6">
        <div
          role="dialog"
          aria-modal
          aria-label="Projects"
          onMouseDown={keepFocusInField}
          className="dialog-in overlay overlay-thick pointer-events-auto flex max-h-[calc(100vh-min(120px,14vh)-24px)] w-[640px] max-w-full flex-col overflow-hidden rounded-[14px] bg-[#1a1a1d] shadow-[inset_0_1px_0_rgb(255_255_255/.08),inset_0_0_0_1px_rgb(255_255_255/.12),0_1px_3px_rgb(0_0_0/.35),0_24px_56px_rgb(0_0_0/.55)]"
        >
          <label className="flex h-14 shrink-0 items-center gap-3 border-b border-white/[.07] px-[18px]">
            <Search size={18} className="shrink-0 text-muted" />
            <input
              ref={input}
              role="combobox"
              aria-expanded
              aria-controls="launcher-list"
              aria-activedescendant={options.length > 0 ? `launcher-option-${at}` : undefined}
              aria-label="Search projects, actions, settings and what was said"
              placeholder="Search projects, actions and settings"
              value={query}
              disabled={!!pending}
              onChange={(e) => setQuery(e.target.value)}
              className="min-w-0 flex-1 bg-transparent text-[17px] text-fg caret-accent outline-none placeholder:text-muted disabled:opacity-60"
            />
            <span aria-hidden className="flex shrink-0">
              <Key chord="Esc" />
            </span>
          </label>
          <div id="launcher-list" role="listbox" aria-label="Projects" className="flex min-h-0 flex-1 flex-col">
            <div ref={list} className="flex min-h-0 flex-1 flex-col gap-0.5 overflow-y-auto px-2 pt-1.5 pb-2">
              {groups
                .filter((group) => group !== ask)
                .map((group) => (
                  <div key={group.label ?? group.title} role="group" aria-label={group.label ?? group.title} className="flex flex-col gap-0.5">
                    {group.title && (group.options.length > 0 || searching) && (
                      <div className="flex items-center gap-2 truncate px-2.5 pt-2.5 pb-1 text-[12px] font-semibold text-tertiary">
                        <span className="truncate">{group.title}</span>
                        {group.title === saidTitle && said.searching && <Loader2 size={12} className="animate-spin" aria-label="Searching" />}
                      </div>
                    )}
                    {searching && group.title === projectsTitle && found.length === 0 && !otherFound && <div className="px-2.5 py-1.5 text-[13px] text-muted">No project names match.</div>}
                    {group.options.map((o) => option(o, index++))}
                    {searching && group.title === saidTitle && (
                      <div className="px-2.5">
                        {fold(query).replace(/\s+/g, "").length < 2 ? (
                          <p className="py-1 text-[13px] text-muted">Type a little more to search what was said.</p>
                        ) : (
                          <SpeechNote query={query} said={said} hits={hits.length} projects={projects ?? []} inScope={inScope} collection={scope?.name} />
                        )}
                      </div>
                    )}
                  </div>
                ))}
            </div>
            {ask && (
              <div role="group" aria-label="Ask" className="shrink-0 border-t border-white/[.07] p-1 px-2">
                {ask.options.map((o) => option(o, index++))}
              </div>
            )}
          </div>
          {pending ? (
            <div className="m-2 mt-0 shrink-0 rounded-[14px] bg-white/[.05] p-4 outline outline-1 -outline-offset-1 outline-white/[.08]">
              <SwitchChoice pending={pending} />
            </div>
          ) : (
            !searching && (
              <div className="flex shrink-0 flex-wrap items-center gap-1.5 border-t border-white/[.07] px-3 py-2.5">
                <Button variant="ghost" pill onClick={() => void pickVideosForNewProject()} className="h-7 px-2.5 text-[12px]">
                  <Upload size={13} /> From videos…
                </Button>
                <Button variant="ghost" pill onClick={() => void openProjectFile()} className="h-7 px-2.5 text-[12px]">
                  <FolderOpen size={13} /> Open file…
                </Button>
                <span className="flex-1" />
                <span className="pr-1 text-[12px] text-muted">Empty project</span>
                {FORMATS.map((f) => (
                  <Button key={f.label} pill title={`New empty ${f.label} project · ${f.hint}`} onClick={() => newProject(f.width, f.height)} className="tabular h-7 gap-1.5 px-2.5 text-[12px]">
                    <FormatShape width={f.width} height={f.height} size={11} />
                    {f.label}
                  </Button>
                ))}
              </div>
            )
          )}
        </div>
      </div>
    </div>
  );
}
