import { AlertCircle, AudioLines, Check, Copy, Ellipsis, FolderPlus, Link2, Loader2, Pause, Play, Plus, SlidersHorizontal, Trash2, UsersRound, WifiOff, X } from "lucide-react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { api, errorText, plainError } from "../../lib/api";
import { addSound, answerRights, copyCredits, importOwn, installYtdlp, isOwn, loadBuiltIn, loadDownloaded, madeByAi, openLink, removeOwn, searchSounds, stopPreview, togglePreview, useReplacing, useSounds } from "../../lib/sounds";
import { pickFiles } from "../../lib/pick";
import { useEditor } from "../../lib/store";
import { useOwnShown, useVideoTeam } from "../../lib/teamItems";
import { addToTeam } from "../../lib/teamShare";
import { creditsNeeded, librarySounds } from "../../lib/usage";
import { MakeSound } from "./MakeSound";
import { FreesoundKey, OPENVERSE, SEARCH_SENDS } from "./FreesoundKey";
import { formatDuration } from "../../lib/time";
import type { Sound, SoundKind } from "../../lib/types";
import { useToastsAbove } from "../Toasts";
import { AUDIO_EXTENSIONS, ImportPlaceholder } from "./assets";
import { OwnHead } from "../team/TeamParts";
import { TeamSounds } from "../team/TeamSounds";
import { Button, Chip, IconButton, LockReason, Menu, SearchField, lockedProps, trapTab, useLockReason } from "../ui";
import { GetYtdlp, Nowrap } from "../YoutubeDialog";

/** Round row action, as on the project's own audio. */
const ACTION = "flex h-7 w-7 shrink-0 items-center justify-center rounded-full transition-colors duration-[120ms] ease-out aria-disabled:cursor-not-allowed aria-disabled:opacity-40";
const MUSIC_IDEAS = ["Upbeat", "Chill", "Cinematic", "Happy", "Lofi", "Epic", "Acoustic", "Electronic"];

/** One sound: clicking it plays it, + or a double click adds it at the playhead, the licence opens its page. */
function SoundRow({ sound, inProject, showKind = true, ready = false }: { sound: Sound; inProject: boolean; showKind?: boolean; /** Just made, so its + shows without pointing at it. */ ready?: boolean }) {
  const preview = useSounds((s) => (s.preview?.id === sound.id ? s.preview : null));
  const adding = useSounds((s) => s.adding.includes(sound.id));
  const progress = useSounds((s) => s.progress[sound.id] ?? 0);
  const lock = useLockReason();
  const own = isOwn(sound);
  const online = !own && sound.provider !== "Built in";
  const license = sound.license === "by" ? "CC BY" : "CC0";
  const licensed = online && sound.license !== null;
  const replacing = useReplacing();
  const team = useVideoTeam();
  // Everyone has Nuzky's own sounds; the others can go to the team the video is for.
  const shares = team && !sound.id.startsWith("nuzky:") ? team.team : null;
  const [menu, setMenu] = useState<{ at: { x: number; y: number }; keyboard: boolean } | null>(null);
  const addLabel = replacing ? `Put it in place of ${replacing.name}` : "Add at playhead";
  return (
    <div
      data-sound={sound.id}
      onContextMenu={(e) => {
        if (!shares) return;
        e.preventDefault();
        setMenu({ at: { x: e.clientX, y: e.clientY }, keyboard: false });
      }}
      onKeyDown={(e) => {
        if (!shares || (e.key !== "ContextMenu" && !(e.shiftKey && e.key === "F10"))) return;
        e.preventDefault();
        const r = (e.target as Element).getBoundingClientRect();
        setMenu({ at: { x: r.left, y: r.bottom + 4 }, keyboard: true });
      }}
      onClick={(e) => e.detail === 1 && !(e.target as Element).closest("button") && togglePreview(sound)}
      onDoubleClick={(e) => !lock && !(e.target as Element).closest("button") && addSound(sound)}
      className={`group relative flex cursor-pointer items-center gap-2.5 rounded-xl p-1.5 focus-within:bg-raised hover:bg-raised ${preview ? "bg-raised" : ""}`}
    >
      <button
        type="button"
        aria-label={preview ? `Stop ${sound.title}` : `Play ${sound.title}`}
        aria-pressed={!!preview}
        title={preview ? "Stop" : "Play"}
        onClick={() => togglePreview(sound)}
        className={`flex h-10 w-10 shrink-0 items-center justify-center rounded-md text-fg ${sound.kind === "music" ? "bg-clip-audio" : "bg-white/[.07]"}`}
      >
        {preview?.loading ? (
          <Loader2 size={16} className="animate-spin" />
        ) : preview ? (
          <Pause size={16} fill="currentColor" />
        ) : (
          <>
            <AudioLines size={18} className="group-focus-within:hidden group-hover:hidden" />
            <Play size={16} fill="currentColor" className="hidden group-focus-within:block group-hover:block" />
          </>
        )}
      </button>
      <div className="flex min-w-0 flex-1 flex-col gap-0.5">
        <span className="truncate text-[13px] text-fg" title={sound.title}>{sound.title}</span>
        {!own && (online || showKind) && (
          <span className="truncate text-[12px] text-muted">
            {sound.mood ? (
              <>
                <span className="inline-block first-letter:uppercase">{sound.mood}</span> · {sound.author}
              </>
            ) : madeByAi(sound) ? (
              sound.provider
            ) : online ? (
              `${sound.author} · ${sound.provider}`
            ) : (
              sound.category
            )}
          </span>
        )}
      </div>
      {licensed && (
        <button
          type="button"
          onClick={() => api.openSoundPage(sound.url).catch((e) => useEditor.getState().toast({ kind: "error", text: errorText(e) }))}
          title={`${license} ${sound.licenseVersion}${sound.license === "by" ? ", needs credit" : ", no credit needed"}. Open its page at ${sound.provider} to check the licence.`}
          aria-label={`${license}: open ${sound.title} at ${sound.provider}`}
          className="shrink-0 rounded-[4px] px-[5px] py-px text-[11px] font-medium text-muted shadow-[inset_0_0_0_1px_rgb(255_255_255/.14)] hover:text-fg"
        >
          {license}
        </button>
      )}
      <span className="grid shrink-0 items-center justify-items-end">
        <span className={`tabular text-[12px] text-muted [grid-area:1/1] ${own || shares ? "group-focus-within:opacity-0 group-hover:opacity-0" : ""}`}>{sound.durationUs > 0 ? formatDuration(sound.durationUs) : ""}</span>
        {shares ? (
          <button
            type="button"
            aria-label={`More about ${sound.title}`}
            aria-haspopup="menu"
            title="More"
            onClick={(e) => {
              const r = e.currentTarget.getBoundingClientRect();
              setMenu({ at: { x: r.left, y: r.bottom + 4 }, keyboard: e.detail === 0 });
            }}
            className={`text-muted opacity-0 [grid-area:1/1] group-focus-within:opacity-100 group-hover:opacity-100 hover:bg-white/[.08] hover:text-fg ${ACTION}`}
          >
            <Ellipsis size={15} />
          </button>
        ) : own && (
          <button
            type="button"
            aria-label={`Remove ${sound.title} from your sounds`}
            title="Remove from your sounds"
            onClick={() => removeOwn(sound)}
            className={`text-muted opacity-0 [grid-area:1/1] group-focus-within:opacity-100 group-hover:opacity-100 hover:bg-white/[.08] hover:text-danger ${ACTION}`}
          >
            <Trash2 size={14} />
          </button>
        )}
      </span>
      {adding ? (
        <button
          type="button"
          aria-label={`Stop adding ${sound.title}`}
          title="Downloading. Click to stop."
          // The second click of a double click on + must not stop the add it started.
          onClick={(e) => e.detail === 1 && api.soundCancel(sound.id)}
          className={`text-muted shadow-[inset_0_0_0_1.5px_rgb(255_255_255/.14)] hover:text-fg ${ACTION}`}
        >
          {progress > 0 && progress < 1 ? <span className="tabular text-[11px]">{Math.round(progress * 100)}%</span> : <Loader2 size={15} className="animate-spin" />}
        </button>
      ) : (
        <>
          {inProject && (
            <span aria-hidden className="flex h-7 w-7 shrink-0 items-center justify-center text-ok group-focus-within:hidden group-hover:hidden" title="In this project">
              <Check size={16} />
            </span>
          )}
          <button
            type="button"
            aria-label={inProject ? `Add ${sound.title} at playhead again, it is in this project` : `Add ${sound.title} at playhead`}
            title={replacing ? addLabel : inProject ? "In this project. Add it again at the playhead" : "Add at playhead"}
            onClick={() => addSound(sound)}
            {...lockedProps(lock)}
            className={`btn-prominent ${ACTION} ${inProject ? "hidden group-focus-within:flex group-hover:flex" : ready ? "" : "opacity-0 group-focus-within:opacity-100 group-hover:opacity-100"}`}
          >
            <Plus size={16} />
          </button>
        </>
      )}
      {menu && shares && (
        <Menu
          label={sound.title}
          at={menu.at}
          keyboard={menu.keyboard}
          onClose={() => setMenu(null)}
          items={[
            { label: addLabel, icon: <Plus size={15} />, run: () => void addSound(sound), disabled: lock },
            {
              label: `Add to ${shares.name}`,
              icon: <UsersRound size={15} />,
              run: () => void addToTeam({ team: shares.id, kind: sound.id.startsWith("youtube:") ? "youtube-song" : "sound", names: [sound.title], rights: sound.license === null, ids: [`sound:${sound.id}`] }),
            },
            ...(own ? ["separator" as const, { label: "Remove from your sounds", icon: <Trash2 size={15} />, danger: true, run: () => void removeOwn(sound) }] : []),
          ]}
        />
      )}
    </div>
  );
}

/** Where online results come from, and the user's own Freesound key. */
function Sources({ onClose }: { onClose: (keyboard: boolean) => void }) {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    ref.current?.focus();
    const outside = (e: PointerEvent) => !ref.current?.contains(e.target as Node) && !(e.target as Element).closest?.("[data-sources-button]") && onClose(false);
    window.addEventListener("pointerdown", outside, true);
    return () => window.removeEventListener("pointerdown", outside, true);
  }, [onClose]);
  return (
    <div
      ref={ref}
      tabIndex={-1}
      role="dialog"
      aria-label="Where to search"
      onKeyDown={(e) => {
        e.stopPropagation();
        if (e.key === "Escape") onClose(true);
        trapTab(e);
      }}
      className="overlay absolute top-[44px] right-3.5 z-20 flex w-[300px] flex-col gap-3 rounded-[12px] p-3 text-[12px] outline-none"
    >
      <p className="text-[13px] font-semibold text-fg">Where to search</p>
      <div className="flex flex-col gap-1">
        <p className="text-[13px] text-fg">Openverse</p>
        <p className="text-muted">{OPENVERSE}</p>
      </div>
      <div className="flex flex-col gap-2 border-t border-white/[.07] pt-3">
        <FreesoundKey />
      </div>
      <p className="border-t border-white/[.07] pt-3 text-muted">{SEARCH_SENDS}</p>
    </div>
  );
}

function SoundSearch({ kind }: { kind: SoundKind }) {
  const query = useSounds((s) => s.search[kind].query);
  const timer = useRef<number | undefined>(undefined);
  useEffect(() => () => window.clearTimeout(timer.current), []);
  // Each search counts against Openverse's limit, so typing waits for a pause.
  const change = (text: string, now = false) => {
    window.clearTimeout(timer.current);
    useSounds.setState((s) => ({ search: { ...s.search, [kind]: { ...s.search[kind], query: text } } }));
    if (now || !text.trim()) searchSounds(kind, text);
    else if (text.trim().length >= 2) timer.current = window.setTimeout(() => searchSounds(kind, text), 600);
  };
  return <SearchField value={query} onChange={change} onEnter={() => change(query, true)} placeholder={kind === "music" ? "Search free music" : "Search sound effects"} />;
}

const useInProject = () => librarySounds(useEditor((s) => s.snap?.project.assets) ?? []);

function OnlineResults({ kind, titled = kind === "effect" }: { kind: SoundKind; titled?: boolean }) {
  const search = useSounds((s) => s.search[kind]);
  const inProject = useInProject();
  if (!search.query.trim()) return null;
  const offline = search.error?.startsWith("OFFLINE");
  return (
    <section aria-label="Online results" className="flex flex-col gap-0.5">
      {titled && <h3 className="mx-1.5 mt-2 mb-1 text-[13px] font-semibold text-fg">Online</h3>}
      {search.sounds.map((sound) => (
        <SoundRow key={sound.id} sound={sound} inProject={inProject.has(sound.id)} />
      ))}
      {search.loading && (
        <div role="status" aria-label="Searching">
          {[0, 1, 2].map((i) => (
          <div key={i} className="flex items-center gap-2.5 p-1.5">
            <div className="skeleton h-10 w-10 shrink-0 rounded-md" />
            <div className="flex flex-1 flex-col gap-1.5">
              <div className="skeleton h-3 w-2/3 rounded" />
              <div className="skeleton h-2.5 w-1/3 rounded" />
            </div>
          </div>
          ))}
        </div>
      )}
      {search.error && offline && (
        <div className="mx-1.5 flex items-center gap-2 text-[12px] text-muted" role="alert">
          <WifiOff size={14} className="shrink-0" />
          <span className="min-w-0 flex-1">You're offline.</span>
          <Button className="h-7 text-[12px]" onClick={() => searchSounds(kind, search.query)}>
            Try again
          </Button>
        </div>
      )}
      {search.error && !offline && (
        <div className="mx-1.5 my-2 flex flex-col items-center gap-2 rounded-xl p-4 text-center" role="alert">
          <p className="text-[13px] font-semibold text-fg">Search didn't work</p>
          <p className="text-[12px] text-muted">{plainError(search.error)}</p>
          <Button className="mt-1 h-7 text-[12px]" onClick={() => searchSounds(kind, search.query)}>
            Try again
          </Button>
        </div>
      )}
      {!search.loading && !search.error && search.page > 0 && search.sounds.length === 0 && (
        <p className="mx-1.5 my-3 text-[12px] text-muted">Nothing free to use in videos matches “{search.query.trim()}”. Try a simpler word in English.</p>
      )}
      {search.more && !search.loading && (
        <Button className="mx-1.5 mt-1 h-7 text-[12px]" onClick={() => searchSounds(kind, search.query, search.page + 1)}>
          More results
        </Button>
      )}
      {search.service && (
        <p className="mx-1.5 mt-3 text-[11px] leading-[15px] text-muted">
          {search.service === "Openverse" && "Search uses Openverse. Nuzky is not endorsed or certified by Openverse. "}Licence data can be wrong, so check a sound's page before you publish.
        </p>
      )}
    </section>
  );
}

const ROW = "flex w-full items-center gap-2.5 rounded-xl p-1.5 text-left";
const TILE = "flex h-10 w-10 shrink-0 items-center justify-center rounded-md bg-white/[.07] text-fg";

/** Copies sound files from this computer into the library; the ones on their way stand under it. */
function AddOwn({ kind }: { kind: SoundKind }) {
  const importing = useSounds((s) => s.importing);
  const add = async () => {
    const picked = await pickFiles({ multiple: true, filters: [{ name: "Audio", extensions: AUDIO_EXTENSIONS }] });
    if (picked?.length) await importOwn(kind, picked);
  };
  return (
    <>
      <button type="button" onClick={add} title="Copied into Nuzky on this computer, ready for all your videos" className={`mb-1 shrink-0 transition-colors duration-[120ms] ease-out hover:bg-raised ${ROW}`}>
        <span className={TILE}>
          <FolderPlus size={18} />
        </span>
        <span className="flex min-w-0 flex-1 flex-col gap-0.5">
          <span className="truncate text-[13px] text-fg">{kind === "music" ? "Add your own music" : "Add your own sounds"}</span>
          <span className="truncate text-[12px] text-muted">MP3, WAV, M4A and more</span>
        </span>
      </button>
      {importing
        .filter((i) => i.kind === kind)
        .flatMap((i) => i.names.map((name, at) => <ImportPlaceholder key={`${i.key}-${at}`} name={name} compact />))}
    </>
  );
}

/** Songs added from links, sounds made by AI and the user's own, read again when the user or an agent adds one to the project. */
function useDownloaded() {
  const assets = useEditor((s) => s.snap?.project.assets.length);
  useEffect(() => {
    loadDownloaded().catch((e) => useEditor.getState().toast({ kind: "error", text: `The sounds you added before could not be read: ${errorText(e)}` }));
  }, [assets]);
  return useSounds((s) => s.downloaded);
}

/** Sounds under their heading with how many there are, without it unless `titled`; nothing when there are none. */
function SoundList({ title, titled = true, sounds, className = "", showKind, ready, before }: { title: string; titled?: boolean; sounds: Sound[]; className?: string; showKind?: boolean; ready?: boolean; /** Between the heading and the sounds. */ before?: ReactNode }) {
  const inProject = useInProject();
  if (sounds.length === 0) return null;
  return (
    <section aria-label={title} className={`flex flex-col gap-0.5 ${className}`}>
      {titled && (
        <h3 className="mx-1.5 mb-1 flex items-baseline gap-1.5 text-[13px] font-semibold text-fg">
          {title} <span className="tabular text-[12px] font-normal text-muted">{sounds.length}</span>
        </h3>
      )}
      {before}
      {sounds.map((sound) => (
        <SoundRow key={sound.id} sound={sound} inProject={inProject.has(sound.id)} showKind={showKind} ready={ready} />
      ))}
    </section>
  );
}

/** The person's own sounds in a video for a team, under the team's: folded to their count, with making and adding one at hand. */
function OwnSounds({ title, kind, count, shown, onToggle, searching, children }: { title: string; kind: SoundKind; count: number; shown: boolean; onToggle: () => void; /** What matches shows, folded or not. */ searching: boolean; children: ReactNode }) {
  if (searching) return <>{children}</>;
  return (
    <section aria-label={title} className="mb-2 flex flex-col gap-0.5 border-b border-white/[.07] pb-2">
      <div className="px-1.5 pb-1">
        <OwnHead title={title} count={count} shown={shown} onToggle={onToggle} />
      </div>
      <MakeSound kind={kind} />
      {shown && (
        <>
          <AddOwn kind={kind} />
          {children}
        </>
      )}
    </section>
  );
}

function Effects() {
  const all = useSounds((s) => s.builtIn);
  const builtIn = all.filter((s) => s.kind === "effect");
  const downloaded = useDownloaded();
  const query = useSounds((s) => s.search.effect.query.trim().toLowerCase());
  const [category, setCategory] = useState<string | null>(null);
  const categories = [...new Set(builtIn.map((s) => s.category ?? ""))];
  const making = useSounds((s) => s.draft.effect.state !== "closed");
  const made = downloaded.filter((s) => madeByAi(s) && s.kind === "effect" && (making || s.title.toLowerCase().includes(query)));
  const own = downloaded.filter((s) => isOwn(s) && s.kind === "effect" && s.title.toLowerCase().includes(query));
  const team = useVideoTeam();
  const [ownShown, toggleOwn] = useOwnShown("effect");
  const shown = builtIn.filter((s) => (query ? [s.title, s.category ?? ""].some((t) => t.toLowerCase().includes(query)) : !category || s.category === category));
  const kinds = !making && !query && (
    <div role="group" aria-label="Kinds of sound effects" className="flex shrink-0 gap-1.5 overflow-x-auto px-1.5 pb-2 [scrollbar-width:none] [&>*]:shrink-0">
      {[null, ...categories].map((c) => (
        <Chip key={c ?? "all"} pressed={category === c} onClick={() => setCategory(c)}>
          {c ?? "All"}
        </Chip>
      ))}
    </div>
  );
  if (team && !making)
    return (
      <div className="flex min-h-0 flex-1 flex-col gap-0.5 overflow-y-auto px-2 pb-3.5">
        <TeamSounds team={team} kind="effect" words={query} />
        <OwnSounds title="Your sounds" kind="effect" count={own.length + made.length} shown={ownShown} onToggle={toggleOwn} searching={!!query}>
          <SoundList title="Added by you" sounds={own} className="mb-2" />
          <SoundList title="Made by AI" sounds={made} className="mb-2" />
        </OwnSounds>
        <SoundList title="Built in" sounds={shown} showKind={!!query || !category} before={kinds} />
        <OnlineResults kind="effect" />
      </div>
    );
  // Kinds and the list scroll together, so the smallest window still shows several sounds.
  return (
    <div className="flex min-h-0 flex-1 flex-col gap-0.5 overflow-y-auto px-2 pb-3.5">
      <MakeSound kind="effect" />
      {making && <SoundList title="Made by AI" sounds={made} ready />}
      {kinds}
      {!making && (
        <>
          <AddOwn kind="effect" />
          {(query || !category) && <SoundList title="Your sounds" sounds={own} className="mb-2" />}
          {(query || !category) && <SoundList title="Made by AI" sounds={made} className="mb-2" />}
          <SoundList title="Built in" titled={!!query || made.length + own.length > 0} sounds={shown} showKind={!!query || !category} />
          <OnlineResults kind="effect" />
        </>
      )}
    </div>
  );
}

/** Where a YouTube or YouTube Music link is pasted; pasting looks the video up at once. */
function LinkField() {
  const url = useSounds((s) => s.link.url);
  const [text, setText] = useState(url);
  useEffect(() => setText(url), [url]);
  const clear = () => {
    setText("");
    openLink("");
  };
  return (
    <form
      className="relative flex h-8 min-w-0 flex-1 items-center"
      onSubmit={(e) => {
        e.preventDefault();
        openLink(text);
      }}
    >
      <Link2 size={14} className="pointer-events-none absolute left-2.5 text-muted" />
      <input
        type="text"
        inputMode="url"
        value={text}
        placeholder="Paste a YouTube link"
        aria-label="Paste a YouTube link"
        spellCheck={false}
        autoComplete="off"
        onChange={(e) => setText(e.target.value)}
        onPaste={(e) => {
          const pasted = e.clipboardData.getData("text").trim();
          if (!pasted || (e.target as HTMLInputElement).value) return;
          e.preventDefault();
          setText(pasted);
          openLink(pasted);
        }}
        onKeyDown={(e) => {
          // Typing must not reach the editor's shortcuts; Escape on an empty field still does.
          if (e.key === "Escape" && !text) return;
          e.stopPropagation();
          if (e.key === "Escape") clear();
        }}
        className={`h-8 w-full text-ellipsis rounded-lg border border-white/[.08] bg-white/[.055] pl-8 text-[13px] text-fg outline-none placeholder:text-muted focus:border-accent ${text ? "pr-7" : "pr-2"}`}
      />
      {text && (
        <button type="button" aria-label="Clear link" onClick={clear} className="absolute right-1.5 flex h-5 w-5 items-center justify-center rounded-full text-muted hover:text-fg">
          <X size={13} />
        </button>
      )}
    </form>
  );
}

/** The video of the pasted link as a row to play and add, or why it can't be. */
function LinkResult() {
  const installing = useSounds((s) => s.installing);
  const progress = useSounds((s) => s.progress["yt-dlp"] ?? 0);
  const link = useSounds((s) => s.link);
  const inProject = useInProject();
  if (link.loading)
    return (
      <div role="status" aria-label="Looking up the link" className="flex items-center gap-2.5 p-1.5">
        <div className="skeleton h-10 w-10 shrink-0 rounded-md" />
        <div className="flex flex-1 flex-col gap-1.5">
          <div className="skeleton h-3 w-2/3 rounded" />
          <div className="skeleton h-2.5 w-1/3 rounded" />
        </div>
      </div>
    );
  if (link.sound) return <SoundRow sound={link.sound} inProject={inProject.has(link.sound.id)} />;
  if (!link.error) return null;
  if (/^YTDLP_(MISSING|OUTDATED)/.test(link.error))
    return <GetYtdlp of="song" className="mx-1.5 mb-1" outdated={link.error.startsWith("YTDLP_OUTDATED")} installing={installing ? progress : null} onInstall={() => installYtdlp(true)} />;
  const offline = link.error.startsWith("OFFLINE");
  return (
    <div role="alert" className="mx-1.5 mb-1 flex items-start gap-2 text-[12px] text-muted">
      {offline ? <WifiOff size={14} className="mt-px shrink-0" /> : <AlertCircle size={14} className="mt-px shrink-0 text-warn" />}
      <span className="min-w-0 flex-1 select-text">
        {plainError(link.error)
          .split(/(yt-dlp)/)
          .map((part, i) => (part === "yt-dlp" ? <Nowrap key={i}>yt-dlp</Nowrap> : part))}
      </span>
      {!link.error.startsWith("INVALID_LINK") && !link.error.startsWith("PLAYLIST") && (
        <Button className="h-7 shrink-0 text-[12px]" onClick={() => openLink(link.url)}>
          Try again
        </Button>
      )}
    </div>
  );
}

/** Asked once, before the first link is looked up: the music's rights are the user's to check. */
function RightsDialog() {
  const open = useSounds((s) => s.rightsFor !== null);
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const d = dialog.current;
    if (!d) return;
    if (!open) return void (d.open && d.close());
    if (!d.open) {
      d.showModal();
      d.focus();
    }
  }, [open]);
  return (
    <dialog
      data-exit
      ref={dialog}
      tabIndex={-1}
      aria-labelledby="youtube-rights-title"
      aria-describedby="youtube-rights-text"
      onCancel={(e) => {
        e.preventDefault();
        answerRights(false);
      }}
      onKeyDown={(e) => {
        // The editor's keys (Space plays, Delete removes) wait until it is answered.
        e.stopPropagation();
        if (e.key === "Enter" && e.target === e.currentTarget) answerRights(true);
        trapTab(e);
      }}
      className="dialog-in overlay overlay-solid fixed inset-0 m-auto w-[440px] rounded-[20px] p-6 text-fg outline-none backdrop:bg-black/45"
    >
      {/* Always there, so it fades out whole when it closes. Answering edits no project, so an agent's run does not lock it. */}
      <LockReason.Provider value={null}>
        <h2 id="youtube-rights-title" className="text-[17px] font-semibold leading-[22px] tracking-[-0.025em]">
          Music from YouTube is yours to clear
        </h2>
        <div id="youtube-rights-text" className="mt-2 flex flex-col gap-2 text-[13px] text-fg/85">
          <p>
            Nuzky downloads only the sound of the video you link, with <Nowrap>yt-dlp</Nowrap> on this computer.
          </p>
          <p>
            You're responsible for having the rights to the music and for following YouTube's Terms of Service. A video with a copyrighted song can be muted, blocked or demonetized.
          </p>
        </div>
        <div className="mt-6 flex justify-end gap-2">
          <Button pill onClick={() => answerRights(false)}>
            Cancel
          </Button>
          <Button pill variant="primary" onClick={() => answerRights(true)}>
            I understand
          </Button>
        </div>
      </LockReason.Provider>
    </dialog>
  );
}

function Music() {
  const query = useSounds((s) => s.search.music.query);
  const linked = useSounds((s) => s.link.sound?.id);
  const downloaded = useDownloaded();
  const builtIn = useSounds((s) => s.builtIn);
  const words = query.trim().toLowerCase();
  const matching = (s: Sound) => !words || [s.title, s.author, s.mood ?? ""].some((t) => t.toLowerCase().includes(words));
  const songs = builtIn.filter((s) => s.kind === "music" && matching(s));
  const making = useSounds((s) => s.draft.music.state !== "closed");
  const made = downloaded.filter((s) => madeByAi(s) && s.kind === "music" && (making || s.title.toLowerCase().includes(words)));
  const shown = downloaded.filter((s) => s.id !== linked && !madeByAi(s) && !isOwn(s) && matching(s));
  const own = downloaded.filter((s) => isOwn(s) && s.kind === "music" && matching(s));
  const team = useVideoTeam();
  const [ownShown, toggleOwn] = useOwnShown("music");
  const ideas = !words && (
    <div role="group" aria-label="Music ideas" className="flex flex-wrap gap-1.5 px-1.5 pb-2">
      {MUSIC_IDEAS.map((idea) => (
        <button key={idea} type="button" onClick={() => searchSounds("music", idea)} className="h-[26px] rounded-full bg-white/[.06] px-2.5 text-[12px] font-medium text-muted transition-colors duration-[120ms] ease-out hover:text-fg">
          {idea}
        </button>
      ))}
    </div>
  );
  if (team && !making)
    return (
      <div className="flex min-h-0 flex-1 flex-col gap-0.5 overflow-y-auto px-2 pb-3.5">
        <LinkResult />
        <TeamSounds team={team} kind="music" words={words} />
        <OwnSounds title="Your music" kind="music" count={own.length + made.length + shown.length} shown={ownShown} onToggle={toggleOwn} searching={!!words}>
          <SoundList title="Added by you" sounds={own} className="mb-2" />
          <SoundList title="Made by AI" sounds={made} className="mb-2" />
          <SoundList title="From YouTube" sounds={shown} className="mb-2" />
        </OwnSounds>
        {ideas}
        <SoundList title="Built in" sounds={songs} />
        {words && <OnlineResults kind="music" titled />}
      </div>
    );
  if (making)
    return (
      <div className="flex min-h-0 flex-1 flex-col gap-0.5 overflow-y-auto px-2 pb-3.5">
        <MakeSound kind="music" />
        <SoundList title="Made by AI" sounds={made} ready />
      </div>
    );
  return (
    <div className="flex min-h-0 flex-1 flex-col gap-0.5 overflow-y-auto px-2 pb-3.5">
      <MakeSound kind="music" />
      <LinkResult />
      {ideas}
      <AddOwn kind="music" />
      <SoundList title="Your music" sounds={own} className="mb-2" />
      <SoundList title="Made by AI" sounds={made} className="mb-2" />
      <SoundList title="Built in" sounds={songs} />
      <SoundList title="From YouTube" sounds={shown} className={songs.length > 0 ? "mt-2" : ""} />
      {words && <OnlineResults kind="music" titled={own.length + made.length + shown.length + songs.length > 0} />}
    </div>
  );
}

/** Music or sound effects to search, preview and add at the playhead. */
export function SoundLibrary({ kind }: { kind: SoundKind }) {
  const [sources, setSources] = useState(false);
  const sourcesButton = useRef<HTMLDivElement>(null);
  const making = useSounds((s) => s.draft[kind].state !== "closed");
  useEffect(() => {
    loadBuiltIn().catch((e) => useEditor.getState().toast({ kind: "error", text: `The built-in sound effects could not be read: ${errorText(e)}` }));
    return () => {
      if (useSounds.getState().preview) stopPreview();
    };
  }, []);
  return (
    <div data-sound-library className="relative flex min-h-0 flex-1 flex-col">
      {/* Describing a new sound takes the place of looking for one. */}
      {!making && <div className="flex shrink-0 items-center gap-1.5 px-3.5 pt-1 pb-2">
        <SoundSearch kind={kind} />
        <div ref={sourcesButton} className="contents">
          <IconButton label="Where to search" data-sources-button aria-haspopup="dialog" aria-expanded={sources} onClick={() => setSources((open) => !open)}>
            <SlidersHorizontal size={16} />
          </IconButton>
        </div>
      </div>}
      {kind === "music" && !making && (
        <div className="flex shrink-0 px-3.5 pb-2">
          <LinkField />
        </div>
      )}
      <RightsDialog />
      {sources && (
        <Sources
          onClose={(keyboard) => {
            setSources(false);
            if (keyboard) sourcesButton.current?.querySelector("button")?.focus();
          }}
        />
      )}
      {kind === "music" ? <Music /> : <Effects />}
    </div>
  );
}

/** How many CC BY sounds and videos play on the timeline; their credits go in the video's description. */
export function CreditsBar() {
  const bar = useRef<HTMLDivElement>(null);
  // A string, so the bar redraws only when it changes.
  const needed = useEditor((s) => (s.snap ? creditsNeeded(s.snap.project) : null));
  // Toasts move above the bar while it shows, so they never cover Copy credits.
  useToastsAbove(bar, !!needed);
  if (!needed) return null;
  return (
    <div ref={bar} className="flex shrink-0 items-center gap-2 border-t border-white/[.07] px-3.5 py-2.5 text-[12px] text-muted">
      <span className="min-w-0 flex-1">{needed}</span>
      <Button pill className="h-7 gap-1.5 text-[12px]" onClick={copyCredits} title="Copy the credits for the video's description">
        <Copy size={13} /> Copy credits
      </Button>
    </div>
  );
}
