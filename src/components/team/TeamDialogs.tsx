import { useEffect, useMemo, useState, type ReactNode } from "react";
import { AlertCircle, AudioLines, Check, Link2, Loader2, Palette, Type } from "lucide-react";
import { api, errorText, plainError } from "../../lib/api";
import { plural } from "../../lib/beatText";
import { useLibrary } from "../../lib/library";
import { installYtdlp, useSounds } from "../../lib/sounds";
import { toast } from "../../lib/store";
import { MAC } from "../../lib/system";
import { change, makeFromTemplate, putFile, teamName, teamSize, tellLeft, thingsOf, useAnswer, useTeamHome } from "../../lib/teamHome";
import { asAccount, ended, expectLeft, loadTeamItems, openTeamHome, teamOf, useTeams } from "../../lib/teams";
import { loadPoster } from "../../lib/templates";
import { formatDuration } from "../../lib/time";
import type { ShareChoices, SharePlan, SongSetup, TemplateInfo } from "../../lib/types";
import { Button, Checkbox, Notice, ProgressBar } from "../ui";
import { GetYtdlp, Nowrap } from "../YoutubeDialog";
import { BringDialog, NewTeamDialog } from "./NewTeamDialog";
import { PersonMark, TeamDialog } from "./parts";

const HERE = MAC ? "your Mac" : "your computer";
const FIELD = "h-8 min-w-0 rounded-lg border border-white/[.08] bg-white/[.055] px-2.5 text-[13px] text-fg outline-none placeholder:text-muted focus:border-accent";
const TEXT = "mt-2 text-[13px] leading-[19px] text-fg/85";

/** Every dialog of Team home. */
export function TeamDialogs() {
  const sharing = useTeamHome((s) => s.sharing);
  const songs = useTeamHome((s) => s.songs);
  return (
    <>
      <NewTeamDialog />
      <BringDialog />
      <LinkDialog />
      {sharing && <ShareTemplate key={sharing.ids[0]} team={sharing.team} id={sharing.ids[0]} place={sharing.all - sharing.ids.length + 1} all={sharing.all} sure={!!sharing.rights} />}
      {songs && <SongsDialog template={songs} />}
      <ReportDialog />
      <AskDialog />
    </>
  );
}

const Failed = ({ children }: { children: ReactNode }) => (
  <p role="alert" className="mt-3 flex items-start gap-1.5 text-[12px] leading-[18px] text-fg">
    <AlertCircle size={14} className="mt-0.5 shrink-0 text-danger" /> {children}
  </p>
);

// --- A song from YouTube ------------------------------------------------------------------------

function LinkDialog() {
  const team = useTeamHome((s) => s.linking);
  return team && <Link key={team} team={team} />;
}

function Link({ team }: { team: string }) {
  const [link, setLink] = useState("");
  const [rights, setRights] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const close = () => useTeamHome.setState({ linking: null });
  const installing = useSounds((s) => s.installing);
  const progress = useSounds((s) => s.progress["yt-dlp"] ?? 0);
  const lacksTool = /^YTDLP_(MISSING|OUTDATED)/.test(error ?? "");
  const why = !link.trim() ? "Paste a link first" : !rights ? "Confirm the rights first" : busy ? "Looking the song up" : lacksTool ? "Download yt-dlp first" : null;
  const add = async (now = false) => {
    if (why && !now) return;
    setBusy(true);
    setError(null);
    try {
      const id = await asAccount((account) => api.teamAddSong(account, team, link.trim(), rights));
      const songs = await asAccount((account) => api.teamItems(account, team, "youtube-song", false));
      const name = songs.find(({ item }) => item.id === id)?.item.name ?? "The song";
      void loadTeamItems(team);
      close();
      toast({ kind: "success", text: `“${name}” is in ${teamName(team)} as a link.` });
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <TeamDialog
      title={`Add a song from YouTube to ${teamName(team)}`}
      onClose={close}
      footer={
        <>
          <Button pill onClick={close}>
            Cancel
          </Button>
          <Button pill variant="primary" disabled={!!why} disabledReason={why ?? undefined} onClick={() => void add()}>
            {busy && <Loader2 size={14} className="animate-spin" />} Add the song
          </Button>
        </>
      }
    >
      <label className={`${FIELD} mt-4 flex h-9 items-center gap-2 focus-within:border-accent`}>
        <Link2 size={15} className="shrink-0 text-muted" />
        <input data-autofocus aria-label="Link of the song" placeholder="youtube.com/watch?v=…" value={link} onChange={(e) => {
            setLink(e.target.value);
            setError(null);
          }} onKeyDown={(e) => e.key === "Enter" && void add()} className="min-w-0 flex-1 bg-transparent outline-none placeholder:text-muted" />
      </label>
      <div className="mt-4 flex">
        <Checkbox label="We have the rights to use this song" checked={rights} onChange={setRights}>
          <span className="flex flex-col gap-1">
            <span className="text-[13px] leading-[18px] text-fg">We have the rights to use this song</span>
            <span className="text-[12px] text-muted">Only the link is shared. Everyone's Nuzky downloads the song on their computer, not on a phone.</span>
          </span>
        </Checkbox>
      </div>
      {lacksTool ? (
        <GetYtdlp
          of="song"
          className="mt-4"
          outdated={!!error?.startsWith("YTDLP_OUTDATED")}
          installing={installing ? progress : null}
          onInstall={() =>
            void installYtdlp(false).then(() => {
              const { installError } = useSounds.getState();
              if (installError) setError(installError);
              else void add(true);
            })
          }
        />
      ) : (
        error && <Failed>{plainError(error)}</Failed>
      )}
    </TeamDialog>
  );
}

// --- Sharing a template -------------------------------------------------------------------------

/** What of a template goes to the team, what everyone adds themselves and what stays; it goes once everything it asks is answered. */
function ShareTemplate({ team, id, place, all, sure }: { team: string; id: string; place: number; all: number; sure: boolean }) {
  const name = teamName(team);
  const [shots, setShots] = useState<Record<string, string>>({});
  /** Whether each sound of an unknown origin is from YouTube, and its link then. */
  const [origins, setOrigins] = useState<Record<string, { youtube: boolean; link: string }>>({});
  const [rights, setRights] = useState(sure);
  const [busy, setBusy] = useState(false);
  const [exists, setExists] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const first = useAnswer(id, () => asAccount((account) => api.teamSharePlan(account, team, id, { empty: [], origins: [] })));
  const plan = first.value;
  const next = () => useTeamHome.setState((s) => ({ sharing: s.sharing && s.sharing.ids.length > 1 ? { ...s.sharing, ids: s.sharing.ids.slice(1) } : null }));

  const choices: ShareChoices = useMemo(
    () => ({
      empty: (plan?.videos ?? []).map((clip) => ({ clipId: clip.clipIds[0], name: shots[clip.clipIds[0]]?.trim() || null })),
      origins: (plan?.unsure ?? []).flatMap((sound) => {
        const said = origins[sound.assetId];
        return said ? [{ assetId: sound.assetId, youtube: said.youtube ? said.link.trim() : null }] : [];
      }),
    }),
    [plan, shots, origins],
  );
  const open = plan?.unsure.some((sound) => !origins[sound.assetId] || (origins[sound.assetId].youtube && !origins[sound.assetId].link.trim()));
  // Some of the sounds asked about go as files, some as links.
  const files = plan ? [...plan.sounds, ...plan.unsure.filter((s) => origins[s.assetId]?.youtube === false).map((s) => s.name)] : [];
  const asksRights = !!plan && (files.length > 0 || plan.fonts.length > 0);
  const why = !plan ? "Reading the template" : plan.stuck.length > 0 ? "Its video's sound can't go to a team" : open ? "Say where each sound is from" : asksRights && !rights ? "Confirm the rights first" : busy ? "Sharing" : null;
  const share = async () => {
    if (why) return;
    setBusy(true);
    setError(null);
    try {
      const item = await asAccount((account) => api.teamShareTemplate(account, team, id, choices, rights, exists));
      await loadTeamItems(team);
      next();
      toast({ kind: "success", text: `“${plan?.name}” is in ${ended(name)}`, action: { label: "Show", run: () => openTeamHome(team, "templates", item) } });
    } catch (e) {
      const text = errorText(e);
      if (text.startsWith("TEMPLATE_EXISTS")) setExists(true);
      else setError(plainError(text));
    } finally {
      setBusy(false);
    }
  };
  return (
    <TeamDialog
      title={plan ? `Share “${plan.name}” with ${name}` : `Share a template with ${name}`}
      onClose={next}
      closable
      width="w-[540px]"
      footer={
        <>
          {all > 1 && <span className="tabular mr-auto text-[12px] text-muted">{`${place} of ${all}`}</span>}
          <Button pill onClick={next}>
            {all > 1 && place < all ? "Skip" : "Cancel"}
          </Button>
          <Button pill variant="primary" disabled={!!why} disabledReason={why ?? undefined} onClick={() => void share()}>
            {busy && <Loader2 size={14} className="animate-spin" />}
            {exists ? "Replace the team's" : "Share"}
          </Button>
        </>
      }
    >
      <div className="scroll-shown -mr-3 min-h-0 flex-1 overflow-y-auto pr-3">
        {first.error ? (
          <Failed>{first.error}</Failed>
        ) : !plan ? (
          <div role="status" className="mt-4 flex items-center gap-2 text-[13px] text-muted">
            <Loader2 size={15} className="animate-spin" /> Looking at what is in it…
          </div>
        ) : (
          <Plan plan={plan} files={files} shots={shots} onShot={(clip, to) => setShots((s) => ({ ...s, [clip]: to }))} origins={origins} onOrigin={(asset, to) => setOrigins((s) => ({ ...s, [asset]: to }))} />
        )}
        {asksRights && (
          <div className="mt-4 flex">
            <Checkbox label="We have the rights to share the music and fonts" checked={rights} onChange={setRights}>
              <span className="text-[13px] leading-[18px] text-fg">{`We have the rights to share the ${[files.length > 0 && "music", plan!.fonts.length > 0 && "fonts"].filter(Boolean).join(" and ")}`}</span>
            </Checkbox>
          </div>
        )}
        {exists && (
          <div className="mt-4">
            <Notice kind="warn" role="status">{`${name} already has a template called “${plan?.name}”. Yours takes its place, and the team's stays in its earlier versions.`}</Notice>
          </div>
        )}
        {error && <Failed>{error}</Failed>}
      </div>
    </TeamDialog>
  );
}

function Plan({ plan, files, shots, onShot, origins, onOrigin }: { plan: SharePlan; files: string[]; shots: Record<string, string>; onShot: (clip: string, name: string) => void; origins: Record<string, { youtube: boolean; link: string }>; onOrigin: (asset: string, to: { youtube: boolean; link: string }) => void }) {
  const heading = "mt-5 text-[13px] font-semibold text-fg";
  const along: [ReactNode, string][] = [
    ...plan.songs.map((song): [ReactNode, string] => [<Link2 size={14} />, `${song}, as a YouTube link everyone downloads from`]),
    ...files.map((sound): [ReactNode, string] => [<AudioLines size={14} />, sound]),
    ...plan.fonts.map((font): [ReactNode, string] => [<Type size={14} />, `The font ${font.family}${font.weight >= 600 ? " Bold" : ""}${font.italic ? " Italic" : ""}`]),
    ...plan.luts.map((lut): [ReactNode, string] => [<Palette size={14} />, `The filter ${lut.name}`]),
  ];
  return (
    <>
      <p className={TEXT}>Everyone in the team can start a video from it. Its texts, cuts and pictures go along.</p>
      {plan.stuck.length > 0 && (
        <div className="mt-4">
          <Notice kind="warn">{`It plays the sound of ${plan.stuck.join(" and ")}, and teams don't share videos. Take ${plan.stuck.length === 1 ? "it" : "them"} out of the project and save the template again.`}</Notice>
        </div>
      )}
      {plan.videos.length > 0 && (
        <section>
          <h3 className={heading}>{plan.videos.length === 1 ? "One video becomes an empty shot" : `${plan.videos.length} videos become empty shots`}</h3>
          <p className="mt-0.5 mb-1.5 text-[12px] text-muted">Teams don't share videos. Say what everyone films in place of yours.</p>
          {plan.videos.map((clip, i) => (
            <div key={clip.clipIds[0]} className="flex items-center gap-3 border-t border-white/[.06] py-2">
              <span className="flex min-w-0 flex-1 flex-col">
                <span className="truncate text-[13px] text-fg" title={clip.name}>
                  {clip.name}
                </span>
                <span className="tabular text-[12px] text-muted">{formatDuration(clip.durationUs)}</span>
              </span>
              <input aria-label={`What everyone films in place of ${clip.name}`} placeholder={`Shot ${i + 1}`} maxLength={80} value={shots[clip.clipIds[0]] ?? clip.shotName ?? ""} onChange={(e) => onShot(clip.clipIds[0], e.target.value)} className={`${FIELD} w-[220px]`} />
            </div>
          ))}
        </section>
      )}
      {plan.unsure.length > 0 && (
        <section>
          <h3 className={heading}>Where are these sounds from?</h3>
          <p className="mt-0.5 mb-1.5 text-[12px] text-muted">An older Nuzky saved them without saying. A song from YouTube goes only as its link.</p>
          {plan.unsure.map((sound) => {
            const said = origins[sound.assetId];
            const choice = (youtube: boolean, label: string) => (
              <button type="button" role="radio" aria-checked={said?.youtube === youtube} onClick={() => onOrigin(sound.assetId, { youtube, link: said?.link ?? "" })} className={`h-7 rounded-full px-3 text-[12px] font-medium shadow-[inset_0_0_0_1px_rgb(255_255_255/.1)] ${said?.youtube === youtube ? "bg-accent-strong text-white shadow-none" : "text-fg hover:bg-white/[.08]"}`}>
                {label}
              </button>
            );
            return (
              <div key={sound.assetId} className="flex flex-col gap-2 border-t border-white/[.06] py-2">
                <div role="radiogroup" aria-label={`Where ${sound.name} is from`} className="flex items-center gap-2">
                  <span className="min-w-0 flex-1 truncate text-[13px] text-fg" title={sound.name}>
                    {sound.name}
                  </span>
                  {choice(false, "Our own file")}
                  {choice(true, "YouTube")}
                </div>
                {said?.youtube && <input autoFocus aria-label={`The YouTube link of ${sound.name}`} placeholder="youtube.com/watch?v=…" value={said.link} onChange={(e) => onOrigin(sound.assetId, { youtube: true, link: e.target.value })} className={FIELD} />}
              </div>
            );
          })}
        </section>
      )}
      {along.length > 0 && (
        <section>
          <h3 className={`${heading} mb-1.5`}>Goes along</h3>
          <ul className="flex flex-col gap-1.5 text-[13px] text-fg/90">
            {along.map(([icon, text], i) => (
              <li key={i} className="flex items-center gap-2">
                <span className="text-muted">{icon}</span>
                <span className="min-w-0 truncate" title={text}>
                  {text}
                </span>
              </li>
            ))}
          </ul>
        </section>
      )}
      {(plan.systemFonts.length > 0 || plan.effects.length > 0) && (
        <section>
          <h3 className={`${heading} mb-1.5`}>{`Stays on ${HERE}`}</h3>
          <ul className="flex flex-col gap-1.5 text-[12px] leading-[17px] text-muted">
            {plan.systemFonts.length > 0 && <li>{`${plan.systemFonts.join(", ")} came with your system. Whoever doesn't have ${plan.systemFonts.length === 1 ? "it" : "them"} sees those texts in another font.`}</li>}
            {plan.effects.length > 0 && <li>{`${plan.effects.join(", ")} ${plan.effects.length === 1 ? "is" : "are"} from a plugin, and plugins aren't shared. Whoever doesn't have ${plan.effects.length === 1 ? "it" : "them"} sees the shot without the effect.`}</li>}
          </ul>
        </section>
      )}
    </>
  );
}

// --- Songs of a template ------------------------------------------------------------------------

/** Asked once, before the first song of a template downloads: the rights are the person's to clear, and yt-dlp gets it. */
function SongsDialog({ template }: { template: TemplateInfo }) {
  const setup = useAnswer<SongSetup>("songs", () => api.songSetup()).value;
  const installing = useSounds((s) => s.installing);
  const progress = useSounds((s) => s.progress["yt-dlp"] ?? 0);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => loadPoster(template), [template]);
  const songs = template.songs.filter((song) => !song.here);
  const close = () => {
    if (useSounds.getState().installing) api.soundCancel("yt-dlp");
    useTeamHome.setState({ songs: null });
  };
  const start = () => {
    useTeamHome.setState({ songs: null });
    makeFromTemplate(template);
  };
  const download = setup?.tool === "download";
  const agree = async () => {
    setError(null);
    try {
      if (!setup?.rights) await api.confirmYoutubeRights();
      if (download) {
        await installYtdlp(false);
        if (!useTeamHome.getState().songs) return;
        const failed = useSounds.getState().installError;
        if (failed) return setError(plainError(failed));
      }
      start();
    } catch (e) {
      setError(plainError(errorText(e)));
    }
  };
  return (
    <TeamDialog
      title={songs.length === 1 ? `“${songs[0].title}” comes from YouTube` : `${songs.length} songs come from YouTube`}
      onClose={close}
      width="w-[460px]"
      footer={
        <>
          <Button pill onClick={start} className="mr-auto">
            {songs.length === 1 ? "Start without it" : "Start without them"}
          </Button>
          <Button pill onClick={close}>
            Cancel
          </Button>
          {setup?.tool !== "install" && (
            <Button pill variant="primary" data-autofocus disabled={!setup || installing} disabledReason="Just a moment" onClick={() => void agree()}>
              {setup?.rights ? "Download and start" : "Agree and start"}
            </Button>
          )}
        </>
      }
    >
      <div className="mt-2 flex flex-col gap-2 text-[13px] leading-[19px] text-fg/85">
        {songs.length > 1 && <p>{songs.map((song) => song.title).join(", ")}</p>}
        <p>
          The team shares only the link. Nuzky downloads the sound to this computer with <Nowrap>yt-dlp</Nowrap>
          {download ? ", a free tool it gets first" : ""}.
        </p>
        {setup?.tool === "install" && (
          <p>
            <Nowrap>yt-dlp</Nowrap> isn't on this computer. Install it, then start the video again, or start without the music and add other.
          </p>
        )}
        {!setup?.rights && <p>You're responsible for having the rights to the music and for following YouTube's Terms of Service. A video with a copyrighted song can be muted, blocked or demonetized.</p>}
      </div>
      {installing && (
        <div role="status" className="mt-4 flex items-center gap-3 text-[12px] text-muted">
          <span className="tabular shrink-0">{`Getting yt-dlp, ${Math.round(progress * 100)}%`}</span>
          <ProgressBar value={progress} label="Downloading yt-dlp" className="flex-1" />
        </div>
      )}
      {error && <Failed>{error}</Failed>}
    </TeamDialog>
  );
}

// --- Reporting ----------------------------------------------------------------------------------

function ReportDialog() {
  const about = useTeamHome((s) => s.reporting);
  return about && <Report key={`${about.team}:${about.item}`} about={about} />;
}

function Report({ about }: { about: { team: string; item: string | null; name: string } }) {
  const [reason, setReason] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const close = () => useTeamHome.setState({ reporting: null });
  const send = async () => {
    setBusy(true);
    setError(null);
    try {
      await asAccount((account) => api.teamReport(account, about.team, about.item, reason.trim()));
      close();
      toast({ kind: "success", text: "Reported. Nuzky's author looks at it." });
    } catch (e) {
      setError(plainError(errorText(e)));
      setBusy(false);
    }
  };
  return (
    <TeamDialog
      title={`Report “${about.name}”`}
      onClose={close}
      footer={
        <>
          <Button pill onClick={close}>
            Cancel
          </Button>
          <Button pill variant="primary" disabled={!reason.trim() || busy} disabledReason={busy ? "Sending" : "Say what is wrong with it"} onClick={() => void send()}>
            {busy && <Loader2 size={14} className="animate-spin" />} Send report
          </Button>
        </>
      }
    >
      <p className={TEXT}>For what should not be shared at all, such as somebody else's work or something illegal. Nuzky's author gets what you write, your address and {about.item ? "this item" : "the team"}. The team is not told.</p>
      <textarea data-autofocus rows={4} aria-label="What is wrong with it" placeholder="What is wrong with it?" maxLength={2000} value={reason} onChange={(e) => setReason(e.target.value)} className="mt-4 resize-none rounded-lg border border-white/[.08] bg-white/[.055] px-2.5 py-2 text-[13px] text-fg outline-none placeholder:text-muted focus:border-accent" />
      {error && <Failed>{error}</Failed>}
    </TeamDialog>
  );
}

// --- Questions ----------------------------------------------------------------------------------

function AskDialog() {
  const asking = useTeamHome((s) => s.asking);
  const view = useTeams((s) => teamOf(s.view, asking?.team));
  const gone = !!asking && !view;
  useEffect(() => {
    if (gone) useTeamHome.setState({ asking: null });
  }, [gone]);
  if (!asking || !view) return null;
  const { team } = view;
  const item = asking.item?.item;
  const close = () => useTeamHome.setState({ asking: null });
  const cancel = (
    <Button pill data-autofocus onClick={close}>
      Cancel
    </Button>
  );
  if (asking.what === "leave") return <Leave team={team.id} name={team.name} admin={team.role === "admin"} onClose={close} />;
  if (asking.what === "close") return <Close team={team.id} name={team.name} onClose={close} />;
  if (asking.what === "rename") return <Rename team={team.id} name={team.name} onClose={close} />;
  if (asking.what === "replace" && asking.item && asking.path) {
    const { path, item: entry } = asking;
    return (
      <TeamDialog
        title={`Replace the file of “${entry.item.name}”?`}
        onClose={close}
        footer={
          <>
            {cancel}
            <Button
              pill
              variant="primary"
              onClick={() => {
                close();
                void putFile(team.id, entry, path, true);
              }}
            >
              We have the rights
            </Button>
          </>
        }
      >
        <p className={TEXT}>{`Everyone in ${team.name} gets the new file. Only share ${entry.item.kind === "font" ? "a font whose licence covers the team" : "music and sounds you have the rights to"}.`}</p>
      </TeamDialog>
    );
  }
  const purge = asking.what === "purge";
  return (
    <TeamDialog
      title={purge ? `Delete “${item?.name}” for good?` : "Empty the Trash?"}
      onClose={close}
      footer={
        <>
          {cancel}
          <Button
            pill
            variant="danger"
            onClick={() => {
              close();
              void change(team.id, (account) => (purge && item ? api.teamPurgeItem(account, team.id, item.id) : api.teamEmptyTrash(account, team.id)));
            }}
          >
            Delete for good
          </Button>
        </>
      }
    >
      <p className={TEXT}>{purge ? "Nobody in the team can bring it back, nor its earlier versions. Videos that use it keep it." : "Nobody in the team can bring back what is in it. Videos that use any of it keep it."}</p>
    </TeamDialog>
  );
}

/** How many of the person's videos are for the team. */
const videosFor = (team: string) => (useLibrary.getState().projects ?? []).filter((p) => p.team?.id === team).length;

const stay = (count: number) => (count === 0 ? "Your videos stay with you." : count === 1 ? "Your video made for it stays with you and keeps working. You'll find it under Personal." : `Your ${count} videos stay with you and keep working. You'll find them under Personal.`);

/** Runs what takes the person out of the team, and tells where their videos are. */
function useGoing(team: string, name: string, onClose: () => void) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const go = async (closed: boolean, run: (account: string) => Promise<unknown>) => {
    const videos = videosFor(team);
    setBusy(true);
    setError(null);
    expectLeft(team, true);
    try {
      await asAccount(run);
      onClose();
      tellLeft(name, videos, closed);
    } catch (e) {
      expectLeft(team, false);
      setError(plainError(errorText(e)));
      setBusy(false);
    }
  };
  return { busy, error, go };
}

function Leave({ team, name, admin, onClose }: { team: string; name: string; admin: boolean; onClose: () => void }) {
  const people = useAnswer(team, () => asAccount((account) => api.teamPeople(account, team)));
  const [heir, setHeir] = useState<string | null>(null);
  const { busy, error, go } = useGoing(team, name, onClose);
  const others = people.value?.members.filter((m) => !m.me) ?? [];
  const only = admin && !!people.value && !others.some((m) => m.role === "admin");
  const chosen = heir ?? others[0]?.id;
  const waiting = !people.value && !people.error;
  return (
    <TeamDialog
      title={only ? `Who takes over ${name}?` : `Leave ${name}?`}
      onClose={onClose}
      footer={
        <>
          <Button pill data-autofocus onClick={onClose}>
            Cancel
          </Button>
          <Button
            pill
            variant={only ? "primary" : "danger"}
            disabled={busy || waiting}
            disabledReason="Just a moment"
            onClick={() =>
              void go(false, async (account) => {
                if (only && chosen) await api.teamSetRole(account, team, chosen, "admin");
                await api.teamLeave(account, team);
              })
            }
          >
            {busy && <Loader2 size={14} className="animate-spin" />}
            {only ? "Hand over and leave" : "Leave"}
          </Button>
        </>
      }
    >
      {only ? (
        <>
          <p className={TEXT}>You're its only admin. Choose who invites people and empties the Trash after you.</p>
          <div role="radiogroup" aria-label="Who takes over" className="mt-3 flex max-h-[264px] flex-col overflow-y-auto">
            {others.map((m) => (
              <button
                key={m.id}
                type="button"
                role="radio"
                aria-checked={m.id === chosen}
                onClick={() => setHeir(m.id)}
                className={`flex min-h-[54px] items-center gap-3 rounded-[10px] px-3 text-left ${m.id === chosen ? "bg-accent/[.18] shadow-[inset_0_0_0_1px_rgb(41_151_255/.45)]" : "hover:bg-white/[.05]"}`}
              >
                <PersonMark name={m.name} className="size-7 text-[12px]" />
                <span className="flex min-w-0 flex-1 flex-col">
                  <span className="truncate text-[13px] font-semibold text-fg">{m.name}</span>
                  <span className="truncate text-[12px] text-muted">{m.email}</span>
                </span>
                {m.id === chosen && <Check size={16} className="shrink-0 text-accent" />}
              </button>
            ))}
          </div>
          <button type="button" onClick={() => useTeamHome.setState({ asking: { what: "close", team } })} className="mt-3 self-start text-[13px] text-accent hover:underline">
            Close the team instead…
          </button>
        </>
      ) : (
        <>
          <p className={TEXT}>Its logos, music, templates and style disappear from your Nuzky. What you added stays with the team.</p>
          <p className="mt-2.5 text-[13px] leading-[19px] text-fg/85">{stay(videosFor(team))}</p>
        </>
      )}
      {error && <Failed>{error}</Failed>}
    </TeamDialog>
  );
}

function Close({ team, name, onClose }: { team: string; name: string; onClose: () => void }) {
  const [typed, setTyped] = useState("");
  const things = useTeams((s) => thingsOf(s.items[team]).length);
  const members = useTeams((s) => teamOf(s.view, team)?.team.members ?? 1);
  const used = useTeams((s) => teamOf(s.view, team)?.team.usedBytes ?? 0);
  const { busy, error, go } = useGoing(team, name, onClose);
  const same = typed.trim().toLowerCase() === name.trim().toLowerCase();
  const run = () => same && !busy && void go(true, (account) => api.teamDelete(account, team));
  return (
    <TeamDialog
      title={members > 1 ? `Close ${name} for everyone?` : `Close ${name}?`}
      onClose={onClose}
      footer={
        <>
          <Button pill onClick={onClose}>
            Cancel
          </Button>
          <Button pill variant="danger" disabled={!same || busy} disabledReason={busy ? "Closing" : "Type the team's name first"} onClick={run}>
            {busy && <Loader2 size={14} className="animate-spin" />} Close the team
          </Button>
        </>
      }
    >
      <p className={TEXT}>{`${things > 0 ? `${things === 1 ? "The one shared thing" : `All ${plural(things, "shared thing")}`}${used > 0 ? ` and their files, ${teamSize(used)},` : ""} are deleted at once. ` : ""}This can't be undone. ${members > 1 ? "Everyone's videos stay with them." : stay(videosFor(team))}`}</p>
      <label className="mt-4 flex flex-col gap-1.5">
        <span className="text-[12px] text-muted">{`Type the team's name, ${name}`}</span>
        <input data-autofocus value={typed} spellCheck={false} onChange={(e) => setTyped(e.target.value)} onKeyDown={(e) => e.key === "Enter" && run()} className={`${FIELD} h-[34px]`} />
      </label>
      {error && <Failed>{error}</Failed>}
    </TeamDialog>
  );
}

function Rename({ team, name, onClose }: { team: string; name: string; onClose: () => void }) {
  const [typed, setTyped] = useState(name);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const why = !typed.trim() ? "Give the team a name" : busy ? "Renaming" : null;
  const save = async () => {
    if (why) return;
    if (typed.trim() === name) return onClose();
    setBusy(true);
    try {
      await asAccount((account) => api.teamRename(account, team, typed.trim()));
      onClose();
    } catch (e) {
      setError(plainError(errorText(e)));
      setBusy(false);
    }
  };
  return (
    <TeamDialog
      title={`Rename ${name}`}
      onClose={onClose}
      footer={
        <>
          <Button pill onClick={onClose}>
            Cancel
          </Button>
          <Button pill variant="primary" disabled={!!why} disabledReason={why ?? undefined} onClick={() => void save()}>
            Rename
          </Button>
        </>
      }
    >
      <input data-autofocus aria-label="Team name" value={typed} maxLength={80} onFocus={(e) => e.currentTarget.select()} onChange={(e) => setTyped(e.target.value)} onKeyDown={(e) => e.key === "Enter" && void save()} className={`${FIELD} mt-4 h-[34px]`} />
      {error && <Failed>{error}</Failed>}
    </TeamDialog>
  );
}
