import { useEffect, useState, type ReactNode } from "react";
import { AlertTriangle, ArrowRight, Image as ImageIcon, LayoutTemplate, Link2, Loader2, Music2, Palette, Plus, RefreshCw, ScrollText, Sparkles, Trash2, Type, UserPlus, WifiOff } from "lucide-react";
import { api } from "../../lib/api";
import { plural } from "../../lib/beatText";
import { formatLabel } from "../../lib/presets";
import { change, isMusic, replaceFile, replaceable, ruleWords, teamBlocked, teamSize, thingsOf, useAnswer, useTeamHome } from "../../lib/teamHome";
import { pickForTeam } from "../../lib/teamShare";
import { asAccount, loadTeamItems, loadTeamStyle, teamOf, useTeams, type TeamTab } from "../../lib/teams";
import { loadPoster, loadTemplates, openSaveTemplate, useTemplates } from "../../lib/templates";
import { ON_THIS_COMPUTER } from "../../lib/system";
import { formatTime } from "../../lib/time";
import { projectDuration, useEditor } from "../../lib/store";
import type { TeamEntry, TeamView, TemplateInfo } from "../../lib/types";
import { CAPSULE, CARD_GRID, PageHeader } from "../home/PageHeader";
import { useColumns } from "../home/Drafts";
import { POSTER_CHIP } from "../home/Poster";
import { CARD_BOX } from "../home/ProjectCard";
import { TemplatePicture } from "../templates/TemplatePicture";
import { TemplateGrid } from "../templates/TemplatesPage";
import { Button, Menu, ProgressBar, SegThumb, tabListKeys, type MenuEntry } from "../ui";
import { CaptionTile, ImageTile, ItemName, Items, LookRow, SoundRow, type ItemProps } from "./items";
import { askInvite, People } from "./People";
import { Empty, Fold, SectionTitle, TextAction } from "./parts";
import { TeamStylePage } from "./TeamStyle";
import { Largest, TeamTrash } from "./TeamTrash";

const TABS: { id: TeamTab; label: string }[] = [
  { id: "everything", label: "Everything" },
  { id: "templates", label: "Templates" },
  { id: "images", label: "Images" },
  { id: "music", label: "Music" },
  { id: "style", label: "Style" },
  { id: "looks", label: "Fonts and filters" },
  { id: "people", label: "People" },
];

const go = (tab: TeamTab) => useTeams.setState({ tab, item: null });

const EMPTY: TeamEntry[] = [];

const of = (entries: TeamEntry[], ...kinds: TeamEntry["item"]["kind"][]) => entries.filter(({ item }) => kinds.includes(item.kind));

/** The team's templates as cards list them, read again whenever its library changes. */
export function useTeamTemplates(team: string): TemplateInfo[] | null {
  const items = useTeams((s) => s.items[team]);
  const key = of(items ?? EMPTY, "template").map(({ item, file }) => `${item.id}:${item.revision}:${item.name}:${file}`).join("|");
  return useAnswer(`${team}|${key}`, () => asAccount((account) => api.teamTemplates(account, team))).value;
}

/** Everything a team shares and the people in it, in place of Templates and Your style while the home screen shows a team. */
export function TeamHome() {
  const view = useTeams((s) => teamOf(s.view, s.shown));
  const id = view?.team.id;
  useEffect(() => {
    if (!id) return;
    void loadTeamItems(id);
    void loadTeamStyle(id);
  }, [id]);
  return view && <Page key={view.team.id} view={view} />;
}

function Page({ view }: { view: TeamView }) {
  const { team, sync } = view;
  const tab = useTeams((s) => s.tab);
  const items = useTeams((s) => s.items[team.id]);
  const error = useTeams((s) => s.error);
  const templates = useTeamTemplates(team.id);
  const [menu, setMenu] = useState<{ at: { x: number; y: number }; keyboard: boolean; back: HTMLElement } | null>(null);
  const blocked = teamBlocked(sync);
  const things = thingsOf(items);
  const admin = team.role === "admin";
  return (
    <>
      <PageHeader title={team.name} detail={[plural(team.members, "person", "people"), items && `${plural(things.length, "thing")} shared`, `${teamSize(team.usedBytes)} of ${teamSize(team.limitBytes)}`, sync.waiting > 0 && (sync.state === "syncing" || sync.state === "downloading") && `sending ${plural(sync.waiting, "change")}…`].filter(Boolean).join(" · ")}>
        {tab !== "people" && admin && (
          <Button pill disabled={!!blocked} disabledReason={blocked ?? undefined} onClick={askInvite} className="h-[34px] shrink-0 gap-[7px]">
            <UserPlus size={15} className="text-muted" /> Invite…
          </Button>
        )}
        <Button
          variant="primary"
          pill
          data-add-to-team
          aria-haspopup="menu"
          disabled={!!blocked}
          disabledReason={blocked ?? undefined}
          onClick={(e) => {
            const r = e.currentTarget.getBoundingClientRect();
            setMenu({ at: { x: r.right, y: r.bottom + 6 }, keyboard: e.detail === 0, back: e.currentTarget });
          }}
          className="h-[34px] shrink-0 gap-[7px]"
        >
          <Plus size={15} /> Add to the team…
        </Button>
      </PageHeader>
      <Tabs tab={tab} />
      <div className="@container min-h-0 flex-1 overflow-y-auto pt-5 pr-10 pb-24 pl-8">
        <Status view={view} />
        {tab === "people" ? (
          <People view={view} />
        ) : tab === "trash" ? (
          <TeamTrash view={view} />
        ) : items === undefined ? (
          error ? (
            <Empty icon={<AlertTriangle size={28} className="text-warn" />} title="What the team shares couldn't be read">
              <span>{error}</span>
              <Button pill onClick={() => void loadTeamItems(team.id)} className="mt-4">
                Try again
              </Button>
            </Empty>
          ) : (
            <Loading />
          )
        ) : tab === "largest" ? (
          <Largest view={view} entries={items} />
        ) : tab === "style" ? (
          <TeamStylePage view={view} entries={items} />
        ) : tab === "templates" ? (
          <TemplatesTab view={view} entries={of(items, "template")} templates={templates} />
        ) : tab === "images" ? (
          <ImagesTab view={view} entries={of(items, "image")} />
        ) : tab === "music" ? (
          <MusicTab view={view} entries={of(items, "sound", "youtube-song")} />
        ) : tab === "looks" ? (
          <LooksTab view={view} entries={of(items, "font", "lut")} />
        ) : things.length === 0 && view.proposals === 0 ? (
          <Empty title={sync.state === "syncing" || sync.state === "downloading" ? `Getting what ${team.name} shares…` : `Nothing is shared in ${team.name} yet`}>
            <span>Add logos, music, a template or rules for the AI, and everyone in the team has them.</span>
            <span className="mt-4 flex gap-2">
              <Button variant="primary" pill disabled={!!blocked} disabledReason={blocked ?? undefined} onClick={() => useTeamHome.setState({ bringing: team.id })}>
                Add what you already have…
              </Button>
              {admin && team.members === 1 && (
                <Button pill onClick={askInvite}>
                  Invite people
                </Button>
              )}
            </span>
          </Empty>
        ) : (
          <Everything view={view} items={items} templates={templates} />
        )}
      </div>
      {menu && <AddMenu team={team.id} {...menu} onClose={() => setMenu(null)} />}
    </>
  );
}

function Tabs({ tab }: { tab: TeamTab }) {
  const chosen = TABS.some((t) => t.id === tab) ? tab : null;
  return (
    <div className="flex shrink-0 items-center gap-3 pr-10 pl-8">
      <div role="tablist" aria-label="What the team shares" onKeyDown={tabListKeys(TABS.map((t) => t.id), chosen, go)} className="seg-track relative flex min-w-0 gap-0.5 overflow-hidden rounded-[9px] p-0.5">
        <SegThumb value={chosen} className="rounded-[7px]" />
        {TABS.map((t, i) => (
          <button
            key={t.id}
            type="button"
            role="tab"
            data-tab={t.id}
            data-seg={t.id}
            aria-selected={t.id === chosen}
            tabIndex={t.id === (chosen ?? TABS[0].id) || (!chosen && i === 0) ? 0 : -1}
            onClick={() => go(t.id)}
            className={`relative h-7 truncate rounded-[7px] px-3 focus-visible:-outline-offset-2 text-[13px] whitespace-nowrap transition-colors duration-[120ms] ease-out ${t.id === chosen ? "font-semibold text-fg" : "font-medium text-muted hover:text-fg"}`}
          >
            {t.label}
          </button>
        ))}
      </div>
      <div className="flex-1" />
      <button type="button" aria-pressed={tab === "trash"} onClick={() => go(tab === "trash" ? "everything" : "trash")} className={`${CAPSULE} h-8 shrink-0 px-3 ${tab === "trash" ? "" : "bg-transparent! text-muted! shadow-none! hover:text-fg!"}`}>
        <Trash2 size={14} /> Trash
      </button>
    </div>
  );
}

// --- How it stands ------------------------------------------------------------------------------

/** What a person should know about the team's library now, the most pressing first; nothing while all is well. */
function Status({ view: { team, sync } }: { view: TeamView }) {
  const trash = useAnswer(`${team.id}:${sync.state}`, () => (sync.state === "storageFull" ? asAccount((account) => api.teamStorage(account, team.id)) : Promise.resolve(null))).value?.trashBytes ?? 0;
  const items = useTeams((s) => s.items[team.id]);
  const line = "mb-5 flex min-h-12 items-center gap-3 rounded-[10px] border px-4 py-2 text-[13px]";
  const quiet = `${line} border-white/[.06] bg-white/[.03] text-muted`;
  const warn = `${line} border-warn/[.28] bg-warn/10 text-warn-fg`;
  const refused = sync.refused;
  const lost = refused.length === 1 && refused[0].code === "NO_FILE" ? items?.find(({ item }) => item.id === refused[0].itemId) : undefined;
  const names = refused.length === 1 ? refused[0].name || "a change" : plural(refused.length, "change");
  if (sync.state === "blocked")
    return (
      <div role="alert" className={warn}>
        <AlertTriangle size={16} className="shrink-0 text-warn" />
        <span className="min-w-0 flex-1">
          <strong className="font-semibold">This team can't be used now.</strong> What is on this computer still plays, but nothing is shared. Write to Nuzky to find out why.
        </span>
      </div>
    );
  if (lost)
    return (
      <div role="alert" className={warn}>
        <AlertTriangle size={16} className="shrink-0 text-warn" />
        <span className="min-w-0 flex-1">
          <strong className="font-semibold">{`${lost.item.name} didn't reach the team.`}</strong> {`Its file is no longer ${ON_THIS_COMPUTER}.`}
        </span>
        {replaceable(lost) && (
          <Button pill onClick={() => void replaceFile(team.id, lost)} className="h-7 shrink-0 px-3 text-[12px]">
            Choose the file…
          </Button>
        )}
        <Button pill onClick={() => void change(team.id, (account) => api.teamDiscardChange(account, team.id, lost.item.id))} className="h-7 shrink-0 px-3 text-[12px]">
          Don't share it
        </Button>
      </div>
    );
  if (refused.length > 0) {
    const full = refused.every((r) => r.code === "STORAGE_FULL");
    return (
      <div role="alert" className={warn}>
        <AlertTriangle size={16} className="shrink-0 text-warn" />
        <span className="min-w-0 flex-1">
          {full ? (
            <>
              <strong className="font-semibold">{`The team is out of space, so ${names} ${refused.length === 1 ? "is" : "are"} waiting.`}</strong> Everything already shared works as before.
            </>
          ) : (
            <>
              <strong className="font-semibold">{`${names.charAt(0).toUpperCase()}${names.slice(1)} ${refused.length === 1 ? "isn't" : "aren't"} with the team.`}</strong> {refused[0].reason}
            </>
          )}
        </span>
        {full && team.role === "admin" && trash > 0 ? (
          <Button pill onClick={() => useTeamHome.setState({ asking: { what: "empty", team: team.id } })} className="h-7 shrink-0 px-3 text-[12px]">
            Empty Trash, frees {teamSize(trash)}
          </Button>
        ) : (
          <Button pill onClick={() => void change(team.id, (account) => api.teamRetry(account, team.id))} className="h-7 shrink-0 px-3 text-[12px]">
            Try again
          </Button>
        )}
        {full ? (
          <TextAction onClick={() => go("largest")}>See what takes space</TextAction>
        ) : (
          <Button
            pill
            onClick={() => void change(team.id, async (account) => { for (const r of refused) await api.teamDiscardChange(account, team.id, r.itemId); })}
            className="h-7 shrink-0 px-3 text-[12px]"
          >
            {refused.length === 1 ? "Discard it" : "Discard them"}
          </Button>
        )}
      </div>
    );
  }
  if (sync.state === "offline")
    return (
      <div role="status" className={quiet}>
        <WifiOff size={16} className="shrink-0" />
        <span className="min-w-0 flex-1">
          <span className="text-fg">You're offline.</span> {sync.waiting > 0 ? `${plural(sync.waiting, "change")} ${sync.waiting === 1 ? "goes" : "go"} to ${team.name} later.` : "Everything here still works."}
        </span>
      </div>
    );
  if (sync.state === "downloading" && sync.done < sync.total)
    return (
      <div role="status" className={quiet}>
        <span className="tabular shrink-0">{`Downloading, ${sync.done} of ${sync.total} here`}</span>
        <ProgressBar value={sync.done / sync.total} label="Downloading what the team shares" className="flex-1" />
      </div>
    );
  if (sync.state === "failed")
    return (
      <div role="alert" className={quiet}>
        <AlertTriangle size={16} className="shrink-0 text-warn" />
        <span className="min-w-0 flex-1 text-fg">{(sync.error ?? "Nuzky couldn't ask the team for news.").replace(/^[A-Z_]+: /, "")}</span>
        <Button pill onClick={() => void api.teamsSyncNow()} className="h-7 shrink-0 px-3 text-[12px]">
          <RefreshCw size={12} /> Try again
        </Button>
      </div>
    );
  return null;
}

function Loading() {
  return (
    <div aria-busy aria-label="Loading what the team shares" className={CARD_GRID}>
      {Array.from({ length: 4 }, (_, i) => (
        <div key={i} className="w-full rounded-[10px] bg-white/[.04]" style={{ aspectRatio: CARD_BOX }} />
      ))}
    </div>
  );
}

// --- Adding -------------------------------------------------------------------------------------

function AddMenu({ team, at, keyboard, back, onClose }: { team: string; at: { x: number; y: number }; keyboard: boolean; back: HTMLElement; onClose: () => void }) {
  const own = useTemplates((s) => s.list)?.filter((t) => !t.builtIn && !t.error) ?? [];
  const snap = useEditor((s) => s.snap);
  useEffect(() => void loadTemplates(), []);
  const project = snap && projectDuration(snap.project) > 0 ? { path: snap.path, name: snap.project.name } : null;
  const items: MenuEntry[] = [
    { label: "What you already have…", icon: <Sparkles size={15} />, run: () => useTeamHome.setState({ bringing: team }) },
    "separator",
    { label: "Images…", icon: <ImageIcon size={15} />, run: () => void pickForTeam(team, "image") },
    { label: "Music…", icon: <Music2 size={15} />, run: () => void pickForTeam(team, "sound", "music") },
    { label: "Sound effects…", icon: <Music2 size={15} />, run: () => void pickForTeam(team, "sound", "effect") },
    { label: "A song from YouTube…", icon: <Link2 size={15} />, run: () => useTeamHome.setState({ linking: team }) },
    {
      label: "One of your templates",
      icon: <LayoutTemplate size={15} />,
      submenu: [
        ...own.map((t) => ({ label: t.name, run: () => shareTemplates(team, [t.id]) })),
        ...(own.length > 0 ? ["separator" as const] : []),
        { label: project ? `Save “${project.name}” as one…` : "Save a video as one…", disabled: project ? null : "Open a project with something on its timeline first.", run: () => project && openSaveTemplate(project) },
      ],
    },
    { label: "A rule for the AI…", icon: <ScrollText size={15} />, run: () => { go("style"); requestAnimationFrame(() => document.querySelector<HTMLElement>("[data-new-rule]")?.focus()); } },
    { label: "Fonts…", icon: <Type size={15} />, run: () => void pickForTeam(team, "font") },
    { label: "Filters…", icon: <Palette size={15} />, run: () => void pickForTeam(team, "lut") },
  ];
  return (
    <Menu
      label="Add to the team"
      items={items}
      at={{ ...at, align: "end" }}
      keyboard={keyboard}
      onClose={(chose) => {
        onClose();
        if (!chose) back.focus();
      }}
    />
  );
}

export const shareTemplates = (team: string, ids: string[]) => ids.length > 0 && useTeamHome.setState({ sharing: { team, ids, all: ids.length } });

// --- Tabs ---------------------------------------------------------------------------------------

/** A template of the team with its picture; a click starts a video from it. */
function TemplateTile({ view, entry, props: { more, marked, template, ...props } }: { view: TeamView; entry: TeamEntry; props: ItemProps }) {
  const { item } = entry;
  const opening = useTeamHome((s) => s.opening === `team:${item.id}`);
  useEffect(() => {
    if (template && !template.error) loadPoster(template);
  }, [template]);
  const n = (value: unknown) => (typeof value === "number" ? value : 0);
  const shots = n(item.meta.shots) || template?.shots.length || 0;
  const [width, height, durationUs] = [n(item.meta.width) || template?.width || 0, n(item.meta.height) || template?.height || 0, n(item.meta.durationUs) || template?.durationUs || 0];
  const away = entry.file === "coming" ? (view.sync.state === "offline" ? "Not here yet" : "Downloading…") : null;
  const line = entry.refused ? entry.refused : (away ?? (entry.waiting && view.sync.state === "offline" ? "Not sent yet" : [width > 0 && formatLabel(width, height), template?.music && `music ${template.music}`].filter(Boolean).join(" · ")));
  return (
    <div
      role="button"
      aria-label={`${item.name}, template, ${plural(shots, "shot")}`}
      title={away ? undefined : `Start a video from “${item.name}”`}
      {...props}
      className="group/item relative flex min-w-0 cursor-default flex-col outline-none"
    >
      <div
        className={`relative isolate w-full overflow-hidden rounded-[10px] bg-stage outline-2 outline-offset-2 after:pointer-events-none after:absolute after:inset-0 after:z-[2] after:rounded-[10px] after:shadow-[inset_0_0_0_1px_rgb(255_255_255/.07)] group-hover/item:after:shadow-[inset_0_0_0_1px_rgb(255_255_255/.35)] ${marked ? "outline-accent" : "outline-transparent group-focus-visible/item:outline-accent"}`}
        style={{ aspectRatio: 1.24 }}
      >
        <div className="absolute inset-0 bg-white/[.04]"><TemplatePicture id={`team:${item.id}`} /></div>
        <div className="absolute inset-x-2.5 bottom-2.5 z-[1] flex items-end justify-between gap-1">
          <span className={`tabular ${POSTER_CHIP}`}>{plural(shots, "shot")}</span>
          <span className={`timecode ${POSTER_CHIP} min-w-[50px] justify-center`}>{formatTime(durationUs, false)}</span>
        </div>
        {(opening || away) && (
          <span className={`absolute top-1/2 left-1/2 z-[3] -translate-x-1/2 -translate-y-1/2 ${POSTER_CHIP}`}>
            {(opening || view.sync.state !== "offline") && <Loader2 size={11} className="animate-spin" />} {opening ? "Opening…" : away}
          </span>
        )}
      </div>
      <div className="mt-2.5 flex min-w-0 items-center gap-2">
        <TemplateName view={view} entry={entry} line={template?.error ? "Can't be opened" : line} bad={!!entry.refused || !!template?.error} />
        {more}
      </div>
    </div>
  );
}

function TemplateName({ view, entry, line, bad }: { view: TeamView; entry: TeamEntry; line: string; bad: boolean }) {
  return (
    <div className="flex min-w-0 flex-1 flex-col gap-[3px]">
      <ItemName view={view} entry={entry} className="text-[14px] leading-[17px] font-semibold" />
      <span className={`tabular truncate text-[12px] leading-[15px] ${bad ? "text-warn" : "text-muted"}`} title={line}>
        {line}
      </span>
    </div>
  );
}

/** A team's templates as cards, each of which starts a video. */
export function TeamTemplates({ view, entries, templates }: { view: TeamView; entries: TeamEntry[]; templates: TemplateInfo[] | null }) {
  return (
    <Items view={view} entries={entries} templates={templates ?? []} label="Templates" className={CARD_GRID}>
      {(entry, props) => <TemplateTile key={entry.item.id} view={view} entry={entry} props={props} />}
    </Items>
  );
}

function TemplatesTab({ view, entries, templates }: { view: TeamView; entries: TeamEntry[]; templates: TemplateInfo[] | null }) {
  const own = useTemplates((s) => s.list);
  useEffect(() => void loadTemplates(), []);
  const mine = own?.filter((t) => !t.builtIn) ?? [];
  const nuzky = own?.filter((t) => t.builtIn) ?? [];
  return (
    <div className="flex flex-col gap-7">
      {entries.length > 0 ? (
        <TeamTemplates view={view} entries={entries} templates={templates} />
      ) : (
        <Nothing title="No templates yet" action={mine.length > 0 ? { label: "Share one of yours", run: () => shareTemplates(view.team.id, [mine[0].id]), menu: mine.map((t) => ({ label: t.name, run: () => shareTemplates(view.team.id, [t.id]) })) } : undefined}>
          {mine.length > 0 ? "Everyone starts a video from one with their own shots." : "Save a finished video as a template first, then share it here."}
        </Nothing>
      )}
      <Fold title="From your own templates" count={mine.length} note="Nobody else in the team sees them">
        <TemplateGrid templates={mine} label="Your templates" />
      </Fold>
      <Fold title="Made by Nuzky" count={nuzky.length} note="Everybody has them">
        <TemplateGrid templates={nuzky} label="Templates made by Nuzky" />
      </Fold>
    </div>
  );
}

const TILES = "grid grid-cols-[repeat(auto-fill,minmax(140px,1fr))] gap-x-4 gap-y-5";

function ImagesTab({ view, entries }: { view: TeamView; entries: TeamEntry[] }) {
  const blocked = teamBlocked(view.sync);
  const add = () => void pickForTeam(view.team.id, "image");
  if (entries.length === 0)
    return (
      <Nothing title="No images yet" action={{ label: "Add images…", run: add, disabled: blocked }}>
        Logos, stickers and end cards everyone puts in their videos.
      </Nothing>
    );
  return (
    <Items
      view={view}
      entries={entries}
      label="Images"
      className={TILES}
      after={
        !blocked && (
          <button type="button" onClick={add} className="flex aspect-square flex-col items-center justify-center gap-2 rounded-[10px] border border-dashed border-white/[.2] text-[12px] font-medium text-muted transition-colors duration-[120ms] ease-out hover:border-white/40 hover:text-fg">
            <Plus size={18} /> Add images
          </button>
        )
      }
    >
      {(entry, props) => <ImageTile key={entry.item.id} view={view} entry={entry} props={props} />}
    </Items>
  );
}

function MusicTab({ view, entries }: { view: TeamView; entries: TeamEntry[] }) {
  const music = entries.filter(isMusic);
  const effects = entries.filter((entry) => !isMusic(entry));
  if (entries.length === 0)
    return (
      <Nothing title="No music yet" action={{ label: "Add music…", run: () => void pickForTeam(view.team.id, "sound", "music"), disabled: teamBlocked(view.sync) }}>
        Songs and sounds you have the rights to. A song from YouTube is shared as a link.
      </Nothing>
    );
  return (
    <div className="flex flex-col gap-6">
      {[["Music", music] as const, ["Sounds", effects] as const].map(
        ([title, list]) =>
          list.length > 0 && (
            <section key={title} aria-label={title}>
              <SectionTitle title={title} count={list.length} />
              <Items view={view} entries={list} label={title} className="-mx-1.5 grid gap-x-8 @min-[960px]:grid-cols-2">
                {(entry, props) => <SoundRow key={entry.item.id} view={view} entry={entry} props={props} />}
              </Items>
            </section>
          ),
      )}
    </div>
  );
}

function LooksTab({ view, entries }: { view: TeamView; entries: TeamEntry[] }) {
  const team = view.team.id;
  const blocked = teamBlocked(view.sync);
  const fonts = of(entries, "font");
  const luts = of(entries, "lut");
  const section = (title: string, kind: "font" | "lut", list: TeamEntry[], none: string) => (
    <section aria-label={title}>
      <SectionTitle title={title} count={list.length}>
        {!blocked && <TextAction onClick={() => void pickForTeam(team, kind)}>{kind === "font" ? "Add fonts…" : "Add filters…"}</TextAction>}
      </SectionTitle>
      {list.length > 0 ? (
        <Items view={view} entries={list} label={title} className="-mx-1.5 grid grid-cols-[repeat(auto-fill,minmax(260px,1fr))] gap-x-4">
          {(entry, props) => <LookRow key={entry.item.id} view={view} entry={entry} props={props} />}
        </Items>
      ) : (
        <p className="text-[13px] text-muted">{none}</p>
      )}
    </section>
  );
  return (
    <div className="flex flex-col gap-7">
      {section("Fonts", "font", fonts, "No fonts yet. A TTF or OTF file whose licence covers the team, and texts look the same for everyone.")}
      {section("Filters", "lut", luts, "No filters yet. A .cube file, as other editors and cameras use.")}
    </div>
  );
}

/** A tab with nothing in it, and the way to put the first thing there. */
function Nothing({ title, action, children }: { title: string; action?: { label: string; run: () => void; disabled?: string | null; menu?: MenuEntry[] }; children: ReactNode }) {
  const [menu, setMenu] = useState<{ x: number; y: number; back: HTMLElement; keyboard: boolean } | null>(null);
  return (
    <Empty title={title}>
      <span>{children}</span>
      {action && (
        <Button
          pill
          disabled={!!action.disabled}
          disabledReason={action.disabled ?? undefined}
          onClick={(e) => {
            if (!action.menu || action.menu.length < 2) return action.run();
            const r = e.currentTarget.getBoundingClientRect();
            setMenu({ x: r.left, y: r.bottom + 6, back: e.currentTarget, keyboard: e.detail === 0 });
          }}
          className="mt-4"
        >
          {action.label}
        </Button>
      )}
      {menu && action?.menu && (
        <Menu
          label={action.label}
          items={action.menu}
          at={menu}
          keyboard={menu.keyboard}
          onClose={(chose) => {
            setMenu(null);
            if (!chose) menu.back.focus();
          }}
        />
      )}
    </Empty>
  );
}

// --- Everything ---------------------------------------------------------------------------------

function Everything({ view, items, templates }: { view: TeamView; items: TeamEntry[]; templates: TemplateInfo[] | null }) {
  const style = useTeams((s) => s.styles[view.team.id]);
  const [row, columns] = useColumns(180);
  const all = (tab: TeamTab) => <TextAction onClick={() => go(tab)}>Show all</TextAction>;
  const shots = of(items, "template");
  const images = of(items, "image");
  const sounds = of(items, "sound", "youtube-song");
  const styles = of(items, "caption-style");
  const looks = of(items, "font", "lut");
  const rules = style?.rules ?? [];
  const proposals = style?.proposals ?? [];
  const counts = [styles.length > 0 && plural(styles.length, "caption style"), rules.length > 0 && plural(rules.length, "rule")].filter(Boolean).join(", ");
  const props = { view, label: "" };
  return (
    <div className="@container flex flex-col gap-7">
      {shots.length > 0 && (
        <section aria-label="Templates">
          <SectionTitle title="Templates" count={shots.length}>
            {all("templates")}
          </SectionTitle>
          <div ref={row}>
            <Items {...props} label="Templates" entries={shots.slice(0, Math.max(2, columns))} templates={templates ?? []} className="grid grid-cols-[repeat(auto-fill,minmax(180px,1fr))] gap-5">
              {(entry, p) => <TemplateTile key={entry.item.id} view={view} entry={entry} props={p} />}
            </Items>
          </div>
        </section>
      )}
      <div className="grid gap-x-10 gap-y-7 @min-[620px]:grid-cols-2 @min-[960px]:grid-cols-3">
        {images.length > 0 && (
          <section aria-label="Images" className="min-w-0">
            <SectionTitle title="Images" count={images.length}>
              {all("images")}
            </SectionTitle>
            <Items {...props} label="Images" entries={images.slice(0, 6)} className="grid grid-cols-3 gap-x-2 gap-y-4">
              {(entry, p) => <ImageTile key={entry.item.id} view={view} entry={entry} props={p} details={false} />}
            </Items>
          </section>
        )}
        {sounds.length > 0 && (
          <section aria-label="Music and sounds" className="min-w-0">
            <SectionTitle title="Music and sounds" count={sounds.length}>
              {all("music")}
            </SectionTitle>
            <Items {...props} label="Music and sounds" entries={sounds.slice(0, 5)} className="-mx-1.5 flex flex-col">
              {(entry, p) => <SoundRow key={entry.item.id} view={view} entry={entry} props={{ ...p, more: null }} />}
            </Items>
          </section>
        )}
        {(counts || proposals.length > 0) && (
          <section aria-label="Style" className="min-w-0">
            <SectionTitle title="Style" count={counts}>
              {all("style")}
            </SectionTitle>
            {styles.length > 0 && (
              <Items {...props} label="Caption styles" entries={styles.slice(0, 2)} className="mb-3 grid grid-cols-2 gap-2">
                {(entry, p) => <CaptionTile key={entry.item.id} view={view} entry={entry} props={{ ...p, more: null }} />}
              </Items>
            )}
            <ul className="text-[13px]">
              {rules.slice(0, 3).map((rule) => (
                <li key={rule.id} className="flex h-8 items-center gap-3 border-t border-white/[.06]">
                  {ruleWords(rule.heading, rule.text).about && <span className="w-[72px] shrink-0 truncate font-semibold text-fg">{ruleWords(rule.heading, rule.text).about}</span>}
                  <span className="truncate text-fg/85">{ruleWords(rule.heading, rule.text).text}</span>
                </li>
              ))}
            </ul>
            {proposals.length > 0 && (
              <button type="button" onClick={() => go("style")} className="flex h-8 w-full items-center gap-2 border-t border-white/[.06] text-left text-[13px] text-fg">
                <Sparkles size={14} className="shrink-0 text-accent" />
                <span className="min-w-0 flex-1 truncate">{proposals.length === 1 ? "AI suggests a change of the style" : `AI suggests ${proposals.length} changes of the style`}</span>
                <span className="flex shrink-0 items-center gap-1 text-[12px] font-medium text-accent">
                  Review <ArrowRight size={12} />
                </span>
              </button>
            )}
          </section>
        )}
      </div>
      {looks.length > 0 && (
        <section aria-label="Fonts and filters">
          <SectionTitle title="Fonts and filters" count={looks.length}>
            {all("looks")}
          </SectionTitle>
          <Items {...props} label="Fonts and filters" entries={looks.slice(0, 4)} className="-mx-1.5 grid grid-cols-[repeat(auto-fill,minmax(230px,1fr))] gap-x-4">
            {(entry, p) => <LookRow key={entry.item.id} view={view} entry={entry} props={p} menu={false} />}
          </Items>
        </section>
      )}
    </div>
  );
}
