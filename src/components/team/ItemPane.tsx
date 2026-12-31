import { useEffect, useRef, type ReactNode } from "react";
import { AlertCircle, Loader2, Pause, Pencil, Play, Trash2, Upload, X } from "lucide-react";
import { api } from "../../lib/api";
import { formatLength } from "../../lib/time";
import { KIND, change, creditOf, cutOf, durationOf, formatOf, itemState, needsNet, pixels, renameItem, replaceFile, replaceable, ruleWords, teamBlocked, teamSize, trashItem, useAnswer, useTeamHome } from "../../lib/teamHome";
import { asAccount, teamOf, useTeams } from "../../lib/teams";
import { loadPoster, useTemplates } from "../../lib/templates";
import { useSounds } from "../../lib/sounds";
import { ON_THIS_COMPUTER } from "../../lib/system";
import type { TeamEntry, TeamRevision, TeamView } from "../../lib/types";
import { Button, FadeImg, IconButton } from "../ui";
import { valueName, valueText } from "../../lib/teamValues";
import { CaptionSwatch, ItemPicture, LookMark, openItem, playItem } from "./items";
import { NameInput, PersonMark, dayOf } from "./parts";

/** The item open in Team home: what it is, who has done what with it, and the ways back. */
export function ItemPane() {
  const view = useTeams((s) => teamOf(s.view, s.shown));
  const id = useTeams((s) => s.item);
  const entry = useTeams((s) => (s.shown ? s.items[s.shown]?.find(({ item }) => item.id === id) : undefined));
  if (!view || !id || !entry) return null;
  return <Pane key={id} view={view} entry={entry} />;
}

/** Closes the pane and gives the keyboard back to the item. */
export function closeItem() {
  const { item } = useTeams.getState();
  openItem(null);
  document.querySelector<HTMLElement>(`[data-item="${item}"]`)?.focus();
}

function Pane({ view, entry }: { view: TeamView; entry: TeamEntry }) {
  const { team, sync } = view;
  const { item } = entry;
  const rule = item.kind === "rule" || item.kind === "setting";
  const renaming = useTeamHome((s) => s.renaming === `pane:${item.id}`);
  const blocked = teamBlocked(sync);
  const state = itemState(entry, sync, ON_THIS_COMPUTER);
  const box = useRef<HTMLElement>(null);
  useEffect(() => {
    // The item keeps the keyboard, so the arrows go on to the next one; the pane follows.
    if (document.activeElement === document.body) box.current?.focus();
  }, []);
  return (
    <aside
      ref={box}
      tabIndex={-1}
      aria-label={`${item.name}, details`}
      onKeyDown={(e) => {
        if (e.key !== "Escape") return;
        e.stopPropagation();
        closeItem();
      }}
      className="pane mr-2 flex w-[340px] shrink-0 flex-col outline-white/[.05] max-[1279px]:absolute max-[1279px]:inset-y-0 max-[1279px]:right-0 max-[1279px]:bottom-2 max-[1279px]:z-20 max-[1279px]:shadow-[0_12px_40px_rgb(0_0_0/.6)]"
    >
      <header className="flex h-12 shrink-0 items-center gap-2 border-b border-white/[.07] pr-2.5 pl-4">
        {renaming ? (
          <NameInput
            initial={item.name}
            label="Name"
            onDone={(name) => void (name === null ? useTeamHome.setState({ renaming: null }) : renameItem(team.id, entry, name))}
          />
        ) : (
          <h2 className="min-w-0 flex-1 truncate text-[14px] font-semibold text-fg" title={item.name}>
            {rule ? `${item.kind === "setting" ? valueName(item.name) : ruleWords(item.name, String(item.meta.text ?? "")).about || "Rule"}, history` : item.name}
          </h2>
        )}
        <IconButton label="Close (Esc)" round onClick={closeItem}>
          <X size={16} />
        </IconButton>
      </header>
      <div className="scroll-shown min-h-0 flex-1 overflow-y-auto">
        {!rule && (
          <div className="flex flex-col gap-4 border-b border-white/[.07] p-4">
            <Preview view={view} entry={entry} />
            <dl className="flex flex-col gap-2.5 text-[13px]">
              <Facts view={view} entry={entry} />
            </dl>
            <div className="flex flex-wrap gap-2">
              {replaceable(entry) && (
                <Button pill disabled={!!blocked} disabledReason={blocked ?? undefined} onClick={() => void replaceFile(team.id, entry)} className="h-7 px-3 text-[12px]">
                  <Upload size={13} /> Replace file…
                </Button>
              )}
              <Button pill disabled={!!blocked} disabledReason={blocked ?? undefined} onClick={() => useTeamHome.setState({ renaming: `pane:${item.id}` })} className="h-7 px-3 text-[12px]">
                <Pencil size={13} /> Rename
              </Button>
            </div>
          </div>
        )}
        {state && (
          <p role="status" className={`border-b border-white/[.07] px-4 py-3 text-[12px] ${state.bad ? "text-warn-fg" : "text-muted"}`}>
            {[state.text, state.why].filter(Boolean).join(". ")}
          </p>
        )}
        <History view={view} entry={entry} rule={rule} />
      </div>
      <footer className="flex shrink-0 items-center gap-2 border-t border-white/[.07] p-3 pl-4">
        <p className="min-w-0 flex-1 text-[12px] text-muted">Can come back for 30 days</p>
        <Button pill disabled={!!blocked} disabledReason={blocked ?? undefined} onClick={() => void trashItem(team.id, entry)} className="h-7 px-3 text-[12px]">
          <Trash2 size={13} /> Move to Trash
        </Button>
      </footer>
    </aside>
  );
}

function Preview({ view, entry }: { view: TeamView; entry: TeamEntry }) {
  const { item } = entry;
  const box = "relative w-full overflow-hidden rounded-[10px] bg-raised shadow-[inset_0_0_0_1px_rgb(255_255_255/.07)]";
  const preview = useSounds((s) => s.preview);
  const playing = !!preview && (preview.id === `team:${item.id}` || preview.id === `youtube:${String(item.meta.videoId)}`);
  if (item.kind === "image" || item.kind === "lut")
    return (
      <div className={`${box} h-[194px]`}>
        <ItemPicture entry={entry} />
      </div>
    );
  if (item.kind === "template") return <TemplatePicture entry={entry} box={box} />;
  if (item.kind === "caption-style")
    return (
      <div className={`${box} h-24`}>
        <CaptionSwatch entry={entry} />
      </div>
    );
  if (item.kind === "font")
    return (
      <div className={`${box} h-24`}>
        <LookMark entry={entry} className="h-full w-full text-[40px]" />
      </div>
    );
  const here = item.kind === "youtube-song" || entry.file === "here";
  return (
    <Button pill disabled={!here} disabledReason="It isn't downloaded yet" onClick={() => playItem(view.team.id, entry)} className="self-start">
      {preview?.loading && playing ? <Loader2 size={14} className="animate-spin" /> : playing ? <Pause size={14} fill="currentColor" /> : <Play size={14} fill="currentColor" />}
      {playing ? "Stop" : "Play"}
    </Button>
  );
}

function TemplatePicture({ entry, box }: { entry: TeamEntry; box: string }) {
  const id = `team:${entry.item.id}`;
  const url = useTemplates((s) => s.posters[id]?.url);
  const version = Date.parse(entry.item.updatedAt);
  const here = entry.file === "here";
  useEffect(() => {
    if (here) loadPoster({ id, modifiedMs: version });
  }, [id, version, here]);
  return <div className={`${box} h-[194px]`}>{url && <FadeImg src={url} alt="" draggable={false} className="absolute inset-0 h-full w-full object-contain" />}</div>;
}

function Fact({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="flex items-baseline justify-between gap-4">
      <dt className="shrink-0 text-muted">{label}</dt>
      <dd className="tabular min-w-0 text-right text-fg [overflow-wrap:anywhere]">{children}</dd>
    </div>
  );
}

function Facts({ view, entry }: { view: TeamView; entry: TeamEntry }) {
  const { item } = entry;
  const used = item.kind === "image" || item.kind === "sound" || item.kind === "youtube-song";
  const videos = useAnswer(`${item.id}:${item.sha256}`, () => (used ? asAccount((account) => api.teamItemVideos(account, view.team.id, item.id)) : Promise.resolve([] as string[]))).value;
  const size = [item.kind === "font" ? cutOf(entry) : item.kind === "template" ? "" : pixels(entry), formatOf(entry) === "NUZKYTEMPLATE" ? "" : formatOf(entry), item.size ? teamSize(item.size) : ""].filter(Boolean).join(", ");
  return (
    <>
      <Fact label="Kind">{item.kind === "sound" ? (item.meta.role === "effect" ? "Sound" : "Music") : KIND[item.kind]}</Fact>
      {size && <Fact label={item.kind === "font" ? "Cut" : "Size"}>{size}</Fact>}
      {durationOf(entry) > 0 && <Fact label="Length">{formatLength(durationOf(entry))}</Fact>}
      {creditOf(entry) && <Fact label="Credit">{creditOf(entry)}</Fact>}
      {videos && videos.length > 0 && <Fact label="In your videos">{videos.length > 3 ? `${videos.slice(0, 3).join(", ")} and ${videos.length - 3} more` : videos.join(", ")}</Fact>}
    </>
  );
}

const says = (rev: TeamRevision): string => (typeof rev.meta.text === "string" ? ruleWords(rev.name, rev.meta.text).text : typeof rev.meta.value === "string" ? valueText(rev.name, rev.meta.value) : "");

/** What a version changed from the one before it. */
function deed(rev: TeamRevision, before: TeamRevision | undefined): string {
  if (!before) return rev.revision === 1 ? "added it" : "changed it";
  if (rev.sha256 !== before.sha256) return "replaced the file";
  if (says(rev) !== says(before)) return "changed it";
  if (rev.name !== before.name) return `renamed it from ${before.name || "no name"}`;
  if (rev.meta.order !== before.meta.order) return "moved it in the list";
  return JSON.stringify(rev.meta) === JSON.stringify(before.meta) ? "moved it to the Trash and back" : "changed it";
}

function History({ view, entry, rule }: { view: TeamView; entry: TeamEntry; rule: boolean }) {
  const { team, sync } = view;
  const { item } = entry;
  const local = item.revision === 0;
  const { value, error, again } = useAnswer(`${item.id}:${item.revision}`, () => (local ? Promise.resolve([] as TeamRevision[]) : asAccount((account) => api.teamItemHistory(account, team.id, item.id))));
  const why = teamBlocked(sync) ?? (sync.state === "offline" ? "You're offline. Putting a version back needs the internet." : entry.waiting ? "Your own change isn't with the team yet." : null);
  const putBack = (rev: TeamRevision) => void change(team.id, (account) => api.teamRevertItem(account, team.id, item.id, rev.revision));
  const title = !rule && <h3 className="px-4 pt-4 pb-1.5 text-[13px] font-semibold text-fg">History</h3>;
  if (local)
    return (
      <>
        {title}
        <p className="px-4 py-3 text-[12px] text-muted">Its history starts once it is with the team.</p>
      </>
    );
  if (!value)
    return (
      <>
        {title}
        {error ? (
          <div role="alert" className="flex flex-col items-start gap-2.5 px-4 py-3 text-[12px] text-muted">
            <span className="flex items-start gap-1.5">
              <AlertCircle size={14} className="mt-px shrink-0" />
              {needsNet(sync, "Earlier versions need the internet.") ?? error}
            </span>
            <Button pill onClick={again} className="h-7 px-3 text-[12px]">
              Try again
            </Button>
          </div>
        ) : (
          <div aria-busy aria-label="Loading the history" className="flex flex-col gap-3 px-4 py-3">
            {[0, 1].map((i) => (
              <div key={i} className="skeleton h-9 rounded-md" />
            ))}
          </div>
        )}
      </>
    );
  // A version somebody's later one beat never held, so the next is told against the one that did.
  const beforeOf = (at: number) => value.slice(at + 1).find((rev) => rev.won);
  const now = value.findIndex((rev) => rev.won);
  return (
    <>
      {title}
      <ol className="flex flex-col">
        {value.map((rev, at) => {
          const before = beforeOf(at);
          const current = at === now;
          const words = says(rev);
          const text = rule && before && says(before) !== words;
          return (
            <li key={rev.revision} data-revision={rev.revision} className={`flex gap-2.5 border-b border-white/[.05] px-4 py-3 last:border-b-0 ${current && rule ? "bg-accent/[.14]" : ""}`}>
              <PersonMark name={rev.author} className="mt-0.5 size-6 text-[11px]" />
              <div className="flex min-w-0 flex-1 flex-col gap-0.5">
                <span className="text-[13px] text-fg [overflow-wrap:anywhere]">
                  {rev.author} {deed(rev, before)}
                </span>
                <span className="text-[12px] text-muted">
                  {dayOf(rev.at, true)}
                  {current ? ", in use now" : rev.won ? "" : ", a later change won"}
                </span>
                {rule && (current || text) && (
                  <span className="mt-1.5 overflow-hidden rounded-lg text-[13px] leading-[19px] [overflow-wrap:anywhere]">
                    {text && before && says(before) && <span className="block bg-danger/20 px-2.5 py-1.5 text-fg/80 line-through">{says(before)}</span>}
                    <span className={`block px-2.5 py-1.5 text-fg ${text ? "bg-ok/20" : "bg-white/[.06]"}`}>{words}</span>
                  </span>
                )}
                {current && rule && before && (
                  <Button pill disabled={!!why || before.fileGone} disabledReason={why ?? undefined} onClick={() => putBack(before)} className="mt-2 h-7 self-start px-3 text-[12px]">
                    Put back the previous one
                  </Button>
                )}
              </div>
              {!current && !(rule && rev === beforeOf(now)) && (
                <Button pill disabled={!!why || rev.fileGone} disabledReason={rev.fileGone ? "The file of this version is no longer kept." : (why ?? undefined)} onClick={() => putBack(rev)} aria-label={`Put back the version of ${dayOf(rev.at, true)}`} className="h-7 shrink-0 self-center px-3 text-[12px]">
                  Put back
                </Button>
              )}
            </li>
          );
        })}
      </ol>
      <p className="px-4 py-3 text-[12px] text-muted">Putting one back is a change too, so nothing here is lost for 90 days.</p>
    </>
  );
}
