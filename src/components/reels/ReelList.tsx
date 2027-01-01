import { useEffect, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { AlertCircle, AlertTriangle, AudioLines, Check, ChevronDown, Film, GalleryVerticalEnd, Loader2, Plug, RefreshCw, Sparkles } from "lucide-react";
import { api } from "../../lib/api";
import { anyAgent, loadAgents, useAgent } from "../../lib/agent";
import { plural } from "../../lib/beatText";
import { openChatGpt, useChatGpt } from "../../lib/chatgpt";
import { useModels } from "../../lib/models";
import { useDock } from "../../lib/dock";
import { useLibrary } from "../../lib/library";
import { useTranscriptView } from "../../lib/speech";
import { REEL_LIMIT_US, candidates, choose, findBlocked, findHere, findHereBlocked, findReels, makeReels, moved, openReel, pickAll, setFinish, setFraming, setPicked, setRejected, stopFindingHere, toggleReelPlay, useReels } from "../../lib/reels";
import { useOnlineLook } from "../../lib/onlineSpeech";
import { about } from "../../lib/onlineWords";
import { openSettings } from "../../lib/settings";
import { useEditor } from "../../lib/store";
import { formatDuration } from "../../lib/time";
import type { ReelCandidate, ReelFinish } from "../../lib/types";
import { AiLock, Bars, Button, Checkbox, LockReason, Menu, ProgressBar, Segmented, type MenuEntry } from "../ui";

function Empty({ icon, title, children, actions }: { icon: React.ReactNode; title: string; children: React.ReactNode; actions?: React.ReactNode }) {
  return (
    <div className="m-auto flex max-w-[440px] flex-col items-center gap-1 px-4 py-6 text-center">
      <span className="text-muted">{icon}</span>
      <p className="mt-1 text-[15px] font-semibold text-fg">{title}</p>
      <p className="text-[13px] text-muted">{children}</p>
      {actions && <div className="mt-3 flex items-center gap-2">{actions}</div>}
    </div>
  );
}

/** The reel's cover once something makes one; until then the empty shape of a vertical video. */
function Thumb() {
  return (
    <span aria-hidden className="flex h-[100px] w-14 shrink-0 items-center justify-center rounded-[7px] border border-dashed border-white/15 text-muted">
      <Film size={14} />
    </span>
  );
}

function Card({ c, current, tabbable, stale }: { c: ReelCandidate; current: boolean; tabbable: boolean; stale: boolean }) {
  const made = c.status === "made";
  const rejected = c.status === "rejected";
  const long = c.durationUs > REEL_LIMIT_US;
  const score = Math.round(c.score * 100);
  const inner = current ? 0 : -1;
  // Found without an AI, a reel is named by the words it opens with, so they stand there once.
  const named = c.hook.startsWith(c.title.replace(/…$/, ""));
  return (
    <div
      role="option"
      aria-selected={current}
      aria-label={`${c.title}, ${formatDuration(c.durationUs)}${made ? ", made" : rejected ? ", rejected" : c.status === "picked" ? ", checked" : ""}`}
      data-reel={c.id}
      tabIndex={tabbable ? 0 : -1}
      onFocus={(e) => e.target === e.currentTarget && !current && choose(c.id)}
      onClick={() => !current && choose(c.id)}
      className={`flex cursor-pointer gap-3 rounded-xl p-2.5 transition-colors duration-[120ms] ease-out focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent ${
        current ? "bg-raised shadow-[inset_0_0_0_2px_var(--color-accent)]" : "bg-white/[.055] shadow-[inset_0_0_0_1px_rgb(255_255_255/.06)] hover:shadow-[inset_0_0_0_1px_rgb(255_255_255/.16)]"
      }`}
    >
      <Thumb />
      <div className={`flex min-w-0 flex-1 flex-col gap-1 ${rejected ? "opacity-45" : ""}`}>
        <div className={`flex gap-2 ${named ? "items-start" : "items-center"}`}>
          {made ? (
            <Check size={16} className="shrink-0 text-ok" aria-label="Made" />
          ) : (
            !rejected && (
              <span onClick={(e) => e.stopPropagation()} className="flex">
                <Checkbox
                  hideLabel
                  tabIndex={inner}
                  label={`Make “${c.title}”`}
                  checked={c.status === "picked" && !stale}
                  disabled={stale}
                  title={stale ? "Its words moved since it was found" : undefined}
                  onChange={(v) => void setPicked(c.id, v)}
                />
              </span>
            )
          )}
          {named ? (
            <span className="line-clamp-3 min-w-0 flex-1 text-[13px] leading-[18px] font-semibold text-fg">“{c.hook}”</span>
          ) : (
            <span className="min-w-0 flex-1 truncate text-[13px] font-semibold text-fg" title={c.title}>
              {c.title}
            </span>
          )}
          <span className={`tabular flex shrink-0 items-center gap-1 text-[12px] ${long ? "text-warn" : "text-muted"}`} title={long ? "Longer than 60 s once cut. Trim it, or make it anyway." : "How long the reel is once cut"}>
            {long && <AlertTriangle size={12} />}
            {formatDuration(c.durationUs)}
          </span>
        </div>
        {!named && <p className="line-clamp-2 text-[13px] leading-[18px] text-fg/90">“{c.hook}”</p>}
        {stale ? (
          <p className="flex items-start gap-1.5 text-[12px] leading-4 text-fg">
            <AlertTriangle size={12} className="mt-0.5 shrink-0 text-warn" />
            Its words moved since it was found. Use Find again.
          </p>
        ) : (
          c.why && <p className="line-clamp-2 text-[12px] leading-4 text-muted">{c.why}</p>
        )}
        <div className="mt-auto flex items-center gap-2 pt-1">
          {made ? (
            <span className="flex-1 text-[12px] text-muted" title={c.projectPath ?? undefined}>
              Made
            </span>
          ) : (
            <span className="flex flex-1 items-center gap-1.5 text-[12px] text-muted" title={`Score ${score} of 100: how well it should work on its own`}>
              <Bars lit={c.score >= 0.75 ? 3 : c.score >= 0.5 ? 2 : 1} />
              <span className="tabular">{score}</span>
              {rejected && <span>· Rejected</span>}
            </span>
          )}
          {made ? (
            // A made reel opens even while the AI edits; switching asks about its changes first.
            <LockReason.Provider value={null}>
              <Button pill tabIndex={inner} className="h-6 px-2.5 text-[12px]" onClick={() => openReel(c, false)}>
                Open
              </Button>
              <Button pill tabIndex={inner} className="h-6 px-2.5 text-[12px]" title="Open it with Export on Reels & TikTok" onClick={() => openReel(c, true)}>
                Export…
              </Button>
            </LockReason.Provider>
          ) : (
            <Button variant="ghost" tabIndex={inner} className="h-6 px-2 text-[12px]" onClick={(e) => (e.stopPropagation(), void setRejected(c.id, !rejected))}>
              {rejected ? "Restore" : "Reject"}
            </Button>
          )}
        </div>
      </div>
    </div>
  );
}

/** The cards are one tab stop: arrows move between them and show each in the preview. */
function Cards({ list, current }: { list: ReelCandidate[]; current: string | null }) {
  const grid = useRef<HTMLDivElement>(null);
  const words = useReels((s) => s.transcript.words);
  const at = Math.max(0, list.findIndex((c) => c.id === current));

  // A card chosen elsewhere, such as the first one on opening, scrolls into view.
  useEffect(() => {
    grid.current?.querySelector(`[data-reel="${current}"]`)?.scrollIntoView({ block: "nearest" });
  }, [current]);

  const onKey = (e: KeyboardEvent<HTMLDivElement>) => {
    const c = list[at];
    if (!c || !(e.target instanceof HTMLElement) || !e.target.dataset.reel) return;
    const mod = e.ctrlKey || e.metaKey;
    const cards = [...(grid.current?.querySelectorAll<HTMLElement>("[data-reel]") ?? [])];
    const columns = Math.max(1, Math.round((grid.current?.clientWidth ?? 1) / (cards[0]?.offsetWidth || 1)));
    const step = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -columns, ArrowDown: columns }[e.key];
    const to = e.key === "Home" ? 0 : e.key === "End" ? list.length - 1 : step !== undefined ? Math.max(0, Math.min(list.length - 1, at + step)) : -1;
    if (to >= 0) {
      e.preventDefault();
      e.stopPropagation();
      choose(list[to].id);
      cards[to]?.focus();
      return;
    }
    const handled = () => (e.preventDefault(), e.stopPropagation());
    // The global key would leave a focused option alone.
    if (e.key === " ") {
      handled();
      toggleReelPlay();
    } else if (e.key === "Enter") {
      handled();
      if (c.status === "made") openReel(c, false);
      else if (c.status === "rejected") void setRejected(c.id, false);
      else void setPicked(c.id, c.status !== "picked");
    } else if (e.key === "Delete" || e.key === "Backspace") {
      handled();
      if (c.status !== "made") void setRejected(c.id, c.status !== "rejected");
    } else if (mod && e.key.toLowerCase() === "a") {
      handled();
      void pickAll();
    } else if (mod && e.key.toLowerCase() === "e" && c.status === "made") {
      handled();
      openReel(c, true);
    }
  };

  return (
    <div ref={grid} role="listbox" aria-label="Reels" onKeyDown={onKey} className="grid min-h-0 flex-1 auto-rows-min grid-cols-[repeat(auto-fill,minmax(320px,1fr))] [@media(max-height:820px)]:grid-cols-[repeat(auto-fill,minmax(290px,1fr))] gap-2 overflow-y-auto p-2 pt-0">
      {list.map((c, i) => (
        <Card key={c.id} c={c} current={c.id === current} tabbable={i === at} stale={moved(c, words)} />
      ))}
    </div>
  );
}

/** A button that opens `items` under itself, or over itself where the window ends. */
function MenuButton({ items, label, children, ...button }: { items: MenuEntry[]; label: string; children: ReactNode } & Omit<Parameters<typeof Button>[0], "onClick">) {
  const [menu, setMenu] = useState<{ at: { x: number; y: number; align: "end"; above: boolean }; keyboard: boolean; back: HTMLElement } | null>(null);
  return (
    <>
      <Button
        {...button}
        aria-haspopup="menu"
        aria-expanded={!!menu}
        onClick={(e) => {
          const r = e.currentTarget.getBoundingClientRect();
          const above = r.bottom + items.length * 32 > window.innerHeight;
          setMenu({ at: { x: r.right, y: above ? r.top - 6 : r.bottom + 6, align: "end", above }, keyboard: e.detail === 0, back: e.currentTarget });
        }}
      >
        {children}
      </Button>
      {menu && (
        <Menu
          label={label}
          minWidth={260}
          at={menu.at}
          keyboard={menu.keyboard}
          items={items}
          onClose={(chose) => {
            const back = menu.back;
            setMenu(null);
            if (!chose) back.focus();
          }}
        />
      )}
    </>
  );
}

/** The ways to have an AI find reels, for who has none here yet. */
const AI_WAYS: MenuEntry[] = [
  { label: "ChatGPT account…", icon: <Sparkles size={15} />, run: openChatGpt },
  { label: "Connect an agent in a terminal…", icon: <Plug size={15} />, run: () => openSettings("ai", "agents") },
  { label: "Look for Claude Code and Codex again", icon: <RefreshCw size={15} />, run: () => void loadAgents() },
];

/** Whether one of the AI panel's agents can be asked; true until they are read. Read again whenever the ChatGPT sign-in or its models change. */
function useHasAi() {
  useChatGpt((s) => s.status);
  useModels((s) => s.lists.chatgpt);
  return useAgent((s) => !s.agents || anyAgent());
}

/** Why Nuzky cannot look by itself now, or null, following the jobs and the transcript it depends on. */
function useHereBlocked() {
  useReels((s) => s.here ?? s.finding);
  useReels((s) => s.job);
  useReels((s) => s.transcript);
  return useEditor(() => findHereBlocked());
}

/** How far finding reels without an AI is, with Stop, which works while an AI edits too. */
function HereProgress({ className = "" }: { className?: string }) {
  const here = useReels((s) => s.here);
  const job = useEditor((s) => (here?.job ? s.jobs[here.job] : undefined));
  const what = here?.step === "transcript" ? "Transcribing the video first" : "Finding reels";
  const progress = job?.progress ?? 0;
  return (
    <div className={`flex items-center gap-2 ${className}`} role="status">
      <div className="flex min-w-0 flex-1 flex-col gap-1 text-left">
        <span className="tabular truncate text-[12px] text-fg">
          {here?.step === "transcript" && job?.phase ? job.phase : what}
          {progress > 0 && ` · ${Math.round(progress * 100)}%`}
        </span>
        <ProgressBar value={progress} label={what} />
      </div>
      <LockReason.Provider value={null}>
        <Button pill className="h-6 shrink-0 px-2.5 text-[12px]" title="Stop looking. The reels stay as they are." onClick={stopFindingHere}>
          Stop
        </Button>
      </LockReason.Provider>
    </div>
  );
}

/** What to do while there are no reels: find them, wait for whoever looks, or why nothing was found. */
function NoReels() {
  const finding = useReels((s) => s.finding);
  const here = useReels((s) => s.here);
  const searched = useReels((s) => s.searched);
  const untranscribed = useReels((s) => s.transcript.untranscribed);
  const agents = useAgent((s) => s.agents);
  const ai = useHasAi();
  const failed = useAgent((s) => s.items[s.items.length - 1]?.kind === "error");
  const blocked = useAgent(() => findBlocked());
  const hereBlocked = useHereBlocked();
  const online = useOnlineLook();
  useEffect(() => {
    if (agents === null) void loadAgents();
  }, [agents]);

  if (finding)
    return (
      <Empty icon={<Loader2 size={20} className="animate-spin text-accent" />} title="Finding reels">
        They show up here as your AI finds them.
      </Empty>
    );
  if (here)
    return (
      <Empty icon={<Loader2 size={20} className="animate-spin text-accent" />} title={here.step === "transcript" ? "Transcribing the video" : "Finding reels"} actions={<HereProgress className="w-[300px]" />}>
        {here.step === "transcript" ? "Then Nuzky looks for reels. You can go on editing." : "You can go on editing."}
      </Empty>
    );
  const first = untranscribed && online?.on && online.missing.durationUs > 0 ? ` ElevenLabs transcribes the video first: ${about(online.missing.price).toLowerCase()}.` : "";
  const withAi = (
    <Button variant="primary" pill disabled={!!blocked} disabledReason={blocked ?? undefined} onClick={findReels} data-find-reels>
      <Sparkles size={15} /> Find reels
    </Button>
  );
  const without = (primary: boolean) => (
    <Button
      variant={primary ? "primary" : "secondary"}
      pill
      disabled={!!hereBlocked}
      disabledReason={hereBlocked ?? undefined}
      title={untranscribed ? "Transcribes the video first" : undefined}
      onClick={() => void findHere()}
      data-find-here
      data-find-reels={primary || undefined}
    >
      <AudioLines size={15} /> {primary ? "Find reels" : "Find without AI"}
    </Button>
  );
  const useAi = (
    <MenuButton pill items={AI_WAYS} label="Use an AI">
      Use an AI <ChevronDown size={14} className="text-muted" />
    </MenuButton>
  );
  const both = (
    <>
      {withAi}
      {without(false)}
    </>
  );
  if (searched === "ai" && failed && ai)
    return (
      <Empty icon={<AlertCircle size={20} className="text-danger" />} title="The AI stopped before finding reels" actions={both}>
        The AI panel says why.
      </Empty>
    );
  if (searched === "ai" && ai)
    return (
      <Empty
        icon={<GalleryVerticalEnd size={20} />}
        title="No reels found"
        actions={
          <>
            <Button pill onClick={() => useDock.setState({ open: true })}>
              Open the AI panel
            </Button>
            {without(false)}
          </>
        }
      >
        Tell your AI what to look for, such as “3 tips, 30 s each”.
      </Empty>
    );
  if (searched === "here")
    return (
      <Empty icon={<GalleryVerticalEnd size={20} />} title="No reels found" actions={ai ? withAi : useAi}>
        An AI understands what is said, so it may still find some.
      </Empty>
    );
  if (!ai)
    return (
      <Empty
        icon={<GalleryVerticalEnd size={20} />}
        title="No reels yet"
        actions={
          <>
            {without(true)}
            {useAi}
          </>
        }
      >
        Nuzky picks moments by how they start, end and sound. An AI picks better, as it understands what is said.{first}
      </Empty>
    );
  return (
    <Empty
      icon={<GalleryVerticalEnd size={20} />}
      title="No reels yet"
      actions={both}
    >
      Your AI picks the moments that work on their own.{first && ` Without AI,${first}`}
    </Empty>
  );
}

/** Find again, by the AI when there is one, and a menu with the other way. */
function FindAgain() {
  const online = useOnlineLook();
  const price = online?.on && online.missing.durationUs > 0 ? `, ElevenLabs transcribes first: ${about(online.missing.price).toLowerCase()}` : "";
  const ai = useHasAi();
  const blocked = useAgent(() => findBlocked());
  const hereBlocked = useHereBlocked();
  const why = ai ? blocked : hereBlocked;
  return (
    <span className="flex items-center">
      <Button
        variant="ghost"
        className="h-7 px-2 text-[12px] text-accent! hover:text-accent!"
        disabled={!!why}
        disabledReason={why ?? undefined}
        title={`${ai ? "Ask your AI again" : `Look again on this computer${price}`}. Reels not made yet are replaced.`}
        onClick={ai ? findReels : () => void findHere()}
      >
        {ai ? <Sparkles size={14} /> : <AudioLines size={14} />} Find again
      </Button>
      <MenuButton
        variant="ghost"
        className="h-7 w-6 px-0"
        aria-label="Other ways to find reels"
        title="Other ways to find reels"
        label="Find reels again"
        items={ai ? [
          { label: "With your AI", icon: <Sparkles size={15} />, disabled: blocked, run: findReels },
          { label: `Without AI, on this computer${price}`, icon: <AudioLines size={15} />, disabled: hereBlocked, run: () => void findHere() },
        ] : AI_WAYS}
      >
        <ChevronDown size={14} />
      </MenuButton>
    </span>
  );
}

const FINISH_STEPS: [keyof ReelFinish, string][] = [
  ["clean", "Remove retakes and fillers"],
  ["captions", "Captions in your style"],
  ["zooms", "Zooms on what is said with emphasis"],
];

/** What each reel gets once made, as a menu of steps to turn on and off. */
function FinishMenu() {
  const finish = useReels((s) => s.finish);
  const on = FINISH_STEPS.filter(([key]) => finish[key]).length;
  return (
    <MenuButton
      pill
      className="h-7 px-3 text-[12px]"
      title="What each reel gets once made"
      label="Each reel gets"
      items={FINISH_STEPS.map(([key, label]) => ({ label, checked: finish[key], run: () => setFinish({ ...finish, [key]: !finish[key] }) }))}
    >
      Each reel gets <span className="tabular text-muted">{on === FINISH_STEPS.length ? "all" : `${on} of ${FINISH_STEPS.length}`}</span>
      <ChevronDown size={14} className="text-muted" />
    </MenuButton>
  );
}

/** Make N reels, or the job making them with its progress and Stop. */
function MakeButton({ picked, blocker }: { picked: number; blocker: string | null }) {
  const id = useReels((s) => s.job);
  const job = useEditor((s) => (id ? s.jobs[id] : undefined));
  if (job?.status === "running")
    return (
      <div className="flex w-[260px] items-center gap-2" role="status">
        <div className="flex min-w-0 flex-1 flex-col gap-1">
          <span className="tabular truncate text-[12px] text-fg">
            {job.phase ?? "Making reels"}
            {job.progress > 0 && ` · ${Math.round(job.progress * 100)}%`}
          </span>
          <ProgressBar value={job.progress} label="Making reels" />
        </div>
        <Button pill className="h-6 shrink-0 px-2.5 text-[12px]" title="Stop. Reels made so far are removed." onClick={() => void api.cancelJob(job.id)}>
          Stop
        </Button>
      </div>
    );
  return (
    <Button variant="primary" pill disabled={picked === 0 || !!blocker} disabledReason={blocker ?? "Check the reels to make"} onClick={() => void makeReels()}>
      {picked > 0 ? `Make ${plural(picked, "reel")}` : "Make reels"}
    </Button>
  );
}

/** Reels from a long video, in the timeline's place: the moments found in it, to check, reject and make. */
export function ReelList({ height }: { height: number }) {
  const project = useEditor((s) => s.snap?.project);
  const path = useEditor((s) => s.snap?.path);
  const current = useReels((s) => s.current);
  const framing = useReels((s) => s.framing);
  const finding = useReels((s) => s.finding);
  const here = useReels((s) => s.here);
  const failed = useReels((s) => s.failed ?? s.hereFailed);
  const missing = useLibrary((s) => s.projects?.find((p) => p.path === path)?.missing ?? 0);
  const list = candidates(project);
  const { view, error } = useTranscriptView();
  // Read once here for the cards and the trim pane.
  useEffect(() => useReels.setState({ transcript: { words: view?.words ?? null, untranscribed: !!view?.untranscribed.length, error } }), [view, error]);
  const picked = list.filter((c) => c.status === "picked" && !moved(c, view?.words ?? null)).length;
  const missingText = missing > 0 ? `${plural(missing, "media file")} ${missing === 1 ? "is" : "are"} missing. Put ${missing === 1 ? "it" : "them"} back where ${missing === 1 ? "it was" : "they were"} to play and make reels.` : null;

  return (
    <section className="pane flex flex-col overflow-hidden" style={{ height }} aria-label="Reels from a long video">
      <AiLock>
        <div className="flex min-h-11 shrink-0 flex-wrap items-center gap-x-2 gap-y-1.5 px-3 py-2">
          <h2 className="text-[13px] font-semibold text-fg">Reels</h2>
          {list.length > 0 && (
            <span className="tabular text-[13px] text-muted">
              {list.length}
              {picked > 0 && ` · ${picked} checked`}
            </span>
          )}
          {list.length > 0 &&
            (here ? (
              <HereProgress className="w-[260px]" />
            ) : finding ? (
              <span className="flex items-center gap-1.5 text-[12px] text-muted" role="status">
                <Loader2 size={14} className="animate-spin text-accent" /> Finding reels…
              </span>
            ) : (
              <FindAgain />
            ))}
          {list.length > 0 && (
            // In a narrow pane these wrap together onto a second row instead of running past its edge.
            <div className="ml-auto flex items-center gap-2">
              <FinishMenu />
              <span className="text-[12px] text-muted">9:16</span>
              <div className="w-[248px]">
                <Segmented
                  label="How the reels fill 9:16"
                  value={framing}
                  onChange={setFraming}
                  options={[
                    { id: "crop", label: "Center crop", title: "The middle of the picture fills the frame; its sides are cut off" },
                    { id: "blur", label: "Blurred background", title: "The whole picture, over a blurred copy of it" },
                  ]}
                />
              </div>
              <MakeButton picked={picked} blocker={missingText ? "Put the missing media back first" : here ? "Wait until Nuzky finishes looking for reels, or stop it" : null} />
            </div>
          )}
        </div>
        {missingText && (
          <p className="mx-3 mb-2 flex items-start gap-1.5 text-[12px] text-fg" role="status">
            <AlertTriangle size={14} className="mt-px shrink-0 text-warn" />
            {missingText}
          </p>
        )}
        {failed && (
          <p className="mx-3 mb-2 flex items-start gap-1.5 text-[12px] text-danger" role="alert">
            <AlertCircle size={14} className="mt-px shrink-0" />
            {failed}
          </p>
        )}
        {list.length > 0 ? <Cards list={list} current={current} /> : <NoReels />}
      </AiLock>
    </section>
  );
}
