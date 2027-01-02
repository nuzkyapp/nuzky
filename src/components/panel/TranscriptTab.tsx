import { ended, projectTeam, useTeams } from "../../lib/teams";
import { useEffect, useMemo, useRef, useState, type MouseEvent, type ReactNode } from "react";
import { AlertCircle, AlertTriangle, Check, ChevronDown, Clock, Copy, Download, FileText, Gauge, RefreshCw, RotateCcw, ScrollText, Scissors, SlidersHorizontal } from "lucide-react";
import {
  captionsCover,
  chooseTake,
  copyTranscript,
  correctWord,
  cutWords,
  removePauses,
  removeRetakes,
  restoreCuts,
  saveTranscript,
  setCutLevel,
  setPauseSpeed,
  setShowCuts,
  speedUpPauses,
  startSpeech,
  transcribeAgain,
  useSpeech,
  useTranscriptView,
} from "../../lib/speech";
import { CUT_KINDS, CUT_LEVEL_NAMES, PAUSE_SPEEDS, count, cutCount, cutsText, missingClips, noPauses, removablePauses, retakeParts, speechBlocker, tokenCounts, tokenize, type Token } from "../../lib/transcript";
import { captionWordsIn } from "../../lib/keywords";
import { useOnlineLook } from "../../lib/onlineSpeech";
import { about } from "../../lib/onlineWords";
import { useEditor } from "../../lib/store";
import { formatDuration } from "../../lib/time";
import type { Clip, Project, Tightness, TranscriptCutView, TranscriptView, UnavailableKind } from "../../lib/types";
import { Button, Checkbox, Menu, RangeInput, Segmented, type MenuEntry } from "../ui";
import { pickAndRelink } from "./assets";
import { JobError, SpeechFields, SpeechJobCard, useSpeechJobs } from "./SpeechControls";
import { OnlineOffer, OnlinePrice } from "./OnlineSpeech";
import { HeardText, useHeardWords } from "./HeardText";
import { TranscriptText } from "./TranscriptText";
import { SuggestZoomsButton, ZoomBar, useZoomSuggestions } from "./TranscriptZooms";
import { BrollBar, SuggestBrollButton, useBrollSuggestions } from "./TranscriptBroll";
import { useChapters } from "../../lib/chapters";
import { ChaptersBar, ChaptersButton } from "./TranscriptChapters";

/** Audio tracks with a checkbox: checked ones are not cut, so music keeps playing across cuts. */
function KeepTracks({ project }: { project: Project }) {
  const tracks = project.tracks.filter((t) => t.kind === "audio");
  if (tracks.length === 0) return null;
  const names = (clips: Clip[]) => {
    const ids = new Set(clips.flatMap((c) => (c.content.type === "media" ? [c.content.assetId] : [])));
    return project.assets.filter((a) => ids.has(a.id)).map((a) => a.name).join(", ");
  };
  return (
    <div className="flex flex-col gap-1.5">
      <span className="text-[12px] text-muted">Keep in place while cutting</span>
      {tracks.map((t) => (
        <Checkbox
          key={t.id}
          label={names(t.clips) || t.name}
          checked={t.keepInPlace}
          title="Checked, this track keeps playing across cuts"
          onChange={(v) => useEditor.getState().edit({ type: "updateTrack", trackId: t.id, keepInPlace: v })}
        />
      ))}
    </div>
  );
}

const UNAVAILABLE: Record<UnavailableKind, string> = {
  missing: "Relink the missing file first",
  unreadable: "A file's words can't be read, see why above",
  changed: "Transcribe the remaining clips first",
};

function UnavailableNotes({ view, project, busy }: { view: TranscriptView; project: Project; busy: boolean }) {
  return view.unavailable.map((u) => {
    const asset = project.assets.find((a) => a.id === u.assetId);
    return (
      <div key={u.assetId} className="flex items-start gap-1.5 text-[12px] text-fg" role="status">
        <AlertTriangle size={14} className="mt-px shrink-0 text-warn" />
        <span className="flex-1">{u.reason}</span>
        {u.kind === "missing" && asset && (
          <Button variant="primary" className="h-7 shrink-0 px-2.5" onClick={() => void pickAndRelink(asset)}>
            Relink…
          </Button>
        )}
        {u.kind === "changed" && (
          <Button variant="primary" className="h-7 shrink-0 px-2.5" data-transcribe disabled={busy} disabledReason="Wait for speech recognition to finish" onClick={() => startSpeech(null)}>
            Transcribe
          </Button>
        )}
      </div>
    );
  });
}

/** "3 words (1.2 s)", or the pauses and hesitations when no word is included: "1 pause, 1 hesitation (0.9 s)". */
const describe = (tokens: Token[]) => (removedUs: number) => `${tokenCounts(tokens)} (${formatDuration(removedUs)})`;

/** What happens to pauses: cut out, or played faster so the picture never jumps. Kept for every project. */
function PauseSpeed() {
  const speed = useSpeech((s) => s.pauseSpeed);
  return (
    <Segmented
      label="Pauses"
      compact
      value={speed ?? 0}
      onChange={(v) => setPauseSpeed(v || null)}
      options={[
        { id: 0, label: "Cut", title: "Cut the pauses out" },
        ...PAUSE_SPEEDS.map((x) => ({ id: x, label: `${x}x`, title: `Play the pauses ${x}x faster instead, so the picture never jumps` })),
      ]}
    />
  );
}

const ms = (us: number) => `${Math.round(us / 1000)} ms`;

/** What a step of the slider cuts, in a sentence: "Shortens pauses over 0.8 s, keeps up to 1.2 s after a sentence, …". */
function tightnessText(t: Tightness): string {
  const sentence = t.sentencePauseUs > t.pauseUs ? `, keeps up to ${formatDuration(t.sentencePauseUs)} after a sentence` : "";
  return `Shortens pauses over ${formatDuration(t.pauseUs)}${sentence} and keeps ${ms(t.beforeWordUs)} before and ${ms(t.afterWordUs)} after a word next to a cut`;
}

/** One slider from Natural to Aggressive for how tight the cuts below are, kept for every personal project or for one of a team. */
function CutLevelSlider({ view }: { view: TranscriptView }) {
  const level = useSpeech((s) => s.cutLevel) ?? view.level;
  const source = useSpeech((s) => s.cutLevelSource);
  const name = CUT_LEVEL_NAMES[level - 1];
  const why = source === "style" ? ". Set from your style" : source === "team" ? ". Set from the team's style" : "";
  return (
    <div
      className="flex items-center gap-2"
      title={`${name}: ${tightnessText(view.tightness)}${why}`}
      onKeyDown={(e) => (e.key === "Delete" || e.key === "Backspace") && e.stopPropagation()}
    >
      <span className="text-[12px] text-muted">Natural</span>
      <RangeInput
        label="How tight cuts are"
        value={level}
        min={1}
        max={CUT_LEVEL_NAMES.length}
        step={1}
        valueText={name}
        onChange={(v) => void setCutLevel(v)}
        className="min-w-0 flex-1"
      />
      <span className="text-[12px] text-muted">Aggressive</span>
    </div>
  );
}

/**
 * How tight the cuts are and what happens to pauses, in a popover beside the prominent cut, so the text keeps the
 * panel's height. A line under the cut names the step and the pauses and opens it too.
 */
function CutSettings({ view, children, pauseButton }: { view: TranscriptView; children: ReactNode; pauseButton: ReactNode }) {
  const level = useSpeech((s) => s.cutLevel) ?? view.level;
  const source = useSpeech((s) => s.cutLevelSource);
  const speed = useSpeech((s) => s.pauseSpeed);
  const team = useTeams(projectTeam(useEditor((s) => s.snap?.project)))?.team;
  const [open, setOpen] = useState<{ keyboard: boolean } | null>(null);
  const box = useRef<HTMLDivElement>(null);
  const closeToTrigger = () => {
    setOpen(null);
    box.current?.querySelector<HTMLElement>("[data-cut-settings]")?.focus();
  };
  useEffect(() => {
    if (!open) return;
    if (open.keyboard) box.current?.querySelector<HTMLElement>("[role=dialog] input")?.focus();
    const outside = (e: Event) => !box.current?.contains(e.target as Node) && setOpen(null);
    const key = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.stopPropagation();
      closeToTrigger();
    };
    window.addEventListener("pointerdown", outside);
    window.addEventListener("focusin", outside);
    window.addEventListener("keydown", key, true);
    return () => {
      window.removeEventListener("pointerdown", outside);
      window.removeEventListener("focusin", outside);
      window.removeEventListener("keydown", key, true);
    };
  }, [open]);
  const toggle = (e: MouseEvent) => setOpen(open ? null : { keyboard: e.detail === 0 });
  const summary = `${CUT_LEVEL_NAMES[level - 1]} · pauses over ${formatDuration(view.tightness.pauseUs)}, ${speed ? `${speed}×` : "cut"}`;
  return (
    <div className="relative flex flex-col gap-1" ref={box}>
      <div className="flex items-stretch gap-2">
        <div className="flex min-w-0 flex-1 flex-col">{children}</div>
        <Button
          className={`h-auto min-h-8 w-9 shrink-0 px-0 ${open ? "bg-white/[.13]" : ""}`}
          data-cut-settings
          aria-label="How tight cuts are"
          aria-haspopup="dialog"
          aria-expanded={!!open}
          title="How tight cuts are and what happens to pauses"
          onClick={toggle}
        >
          <SlidersHorizontal size={15} />
        </Button>
      </div>
      <button type="button" className="tabular self-start text-[12px] text-muted hover:text-fg" data-cut-summary aria-haspopup="dialog" onClick={toggle}>
        {summary}
      </button>
      {open && (
        <div
          data-exit
          role="dialog"
          aria-label="How tight cuts are"
          onKeyDown={(e) => e.stopPropagation()}
          className="overlay overlay-solid menu-in absolute inset-x-0 top-full z-50 mt-1 flex origin-top flex-col gap-3 rounded-xl p-3"
        >
          <CutLevelSlider view={view} />
          {team && source === "team" && <p className="text-[12px] text-muted">{`${ended(`From the style of ${team.name}`)} Moving it holds for this video only.`}</p>}
          {source === "chosen" && <p className="text-[12px] text-muted">{team ? "Only for this video. AI cuts this way too." : "AI cuts this way too"}</p>}
          <div className="flex flex-wrap items-center justify-end gap-x-2 gap-y-2">
            <span className="tabular mr-auto whitespace-nowrap text-[12px] text-muted">Pauses over {formatDuration(view.tightness.pauseUs)}</span>
            <PauseSpeed />
            {pauseButton}
          </div>
        </div>
      )}
    </div>
  );
}

/** The transcript as text, as the panel shows it: copied, or saved in a .txt file with or without the paragraphs' times. */
function SaveTranscriptButton() {
  const [menu, setMenu] = useState<{ at: { x: number; y: number; align: "end" }; keyboard: boolean; back: HTMLElement } | null>(null);
  return (
    <>
      <Button
        className="h-6 gap-1 px-2 text-[12px]"
        data-save-transcript
        aria-haspopup="menu"
        aria-expanded={!!menu}
        title="Copy the transcript or save it as text"
        onClick={(e) => {
          const box = e.currentTarget.getBoundingClientRect();
          setMenu(menu ? null : { at: { x: box.right, y: box.bottom + 4, align: "end" }, keyboard: e.detail === 0, back: e.currentTarget });
        }}
      >
        <Download size={13} /> Save <ChevronDown size={12} className="text-muted" />
      </Button>
      {menu && (
        <Menu
          label="Save the transcript"
          at={menu.at}
          keyboard={menu.keyboard}
          minWidth={200}
          items={[
            { label: "Copy text", icon: <Copy size={14} />, run: () => void copyTranscript() },
            { label: "Save as text…", icon: <FileText size={14} />, run: () => void saveTranscript(false) },
            { label: "Save with times…", icon: <Clock size={14} />, run: () => void saveTranscript(true) },
          ]}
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

/** The cuts made from the transcript: whether their words show struck through, and Restore by kind. */
function CutsRow({ cuts }: { cuts: TranscriptCutView[] }) {
  const show = useSpeech((s) => s.showCuts);
  const [menu, setMenu] = useState<{ at: { x: number; y: number; align: "end" }; keyboard: boolean; back: HTMLElement } | null>(null);
  if (cuts.length === 0) return null;
  const kinds = CUT_KINDS.map((kind) => [kind, cuts.filter((c) => c.kind === kind)] as const).filter(([, of]) => of.length > 0);
  const items: MenuEntry[] = kinds.map(([kind, of]) => ({ label: cutsText(of, kind), run: () => void restoreCuts(of.map((c) => c.id), cutsText(of, kind)) }));
  if (kinds.length > 1) items.push("separator", { label: `All ${cutsText(cuts, null)}`, run: () => void restoreCuts(cuts.map((c) => c.id), cutsText(cuts, null)) });
  return (
    <div className="flex items-center gap-2">
      <Checkbox label={`Show ${cutCount(cuts.length, null)}`} checked={show} title="Cut words stay in the text, struck through, where they were" onChange={setShowCuts} />
      <Button
        className="ml-auto h-7 gap-1 px-2 text-[12px]"
        aria-haspopup="menu"
        aria-expanded={!!menu}
        title="Bring cuts of one kind back onto the timeline"
        onClick={(e) => {
          const box = e.currentTarget.getBoundingClientRect();
          setMenu(menu ? null : { at: { x: box.right, y: box.bottom + 4, align: "end" }, keyboard: e.detail === 0, back: e.currentTarget });
        }}
      >
        <RotateCcw size={13} /> Restore <ChevronDown size={12} className="text-muted" />
      </Button>
      {menu && (
        <Menu
          label="Restore cuts"
          at={menu.at}
          keyboard={menu.keyboard}
          minWidth={220}
          items={items}
          onClose={(chose) => {
            const back = menu.back;
            setMenu(null);
            if (!chose) back.focus();
          }}
        />
      )}
    </div>
  );
}

/** Text-based editing: the timeline's speech as text; deleting words cuts the video. */
export function TranscriptTab() {
  const project = useEditor((s) => s.snap!.project);
  const { view, error } = useTranscriptView();
  const { running, last } = useSpeechJobs("transcript");
  const blocker = speechBlocker(project);
  const showCuts = useSpeech((s) => s.showCuts);
  const tokens = useMemo(() => (view ? tokenize(view, showCuts) : []), [view, showCuts]);
  const tracks = project.tracks;
  const captions = useMemo(() => captionWordsIn(tracks, tokens.map((t) => (t.kind === "word" ? t : { startUs: 0, endUs: 0 }))), [tracks, tokens]);
  const pauses = view ? removablePauses(view) : { count: 0, us: 0 };
  const unavailable = view?.unavailable ?? [];
  const missing = view ? missingClips(project, view.untranscribed.filter((id) => !unavailable.some((u) => u.assetId === id))) : 0;
  const cutBlocker = unavailable.length ? UNAVAILABLE[unavailable[0].kind] : missing > 0 ? "Transcribe the remaining clips first" : null;
  const unreadable = unavailable.filter((u) => u.kind !== "changed");
  const stuck = view?.untranscribed.length && view.untranscribed.every((id) => unreadable.some((u) => u.assetId === id)) ? unreadable[0] : undefined;
  const level = useSpeech((s) => s.cutLevel);
  const speed = useSpeech((s) => s.pauseSpeed);
  const counting = view && ((level !== null && view.level !== level) || (view.pauseSpeed ?? null) !== speed);
  const tightBlocker = cutBlocker ?? (counting ? "Wait until the cuts of this step are counted" : null);
  // Hesitations are heard in the sound; cutting before it is prepared would leave them in.
  const preparing = useEditor((s) => Object.entries(s.jobs).some(([id, j]) => id.startsWith("audio:") && j.status === "running"));
  const retakesBlocker = tightBlocker ?? (preparing ? "Wait until the sound is prepared" : view?.roughCutError) ?? null;
  const busy = !!running;
  const online = useOnlineLook();
  const again = () => void startSpeech(null, true);
  const remade = useMemo(() => !!view && captionsCover(project, view), [project, view]);
  const againTitle = remade ? "Transcribe again and make the captions again" : "Transcribe again";
  const price = online?.on && online.again.durationUs > 0 ? `. ${about(online.again.price)} on ElevenLabs` : "";
  const chaptersOpen = useChapters((s) => s.open);
  const heard = useHeardWords();
  const zooms = useZoomSuggestions(view);
  const broll = useBrollSuggestions(view);

  const removeAll = () => view && (speed ? speedUpPauses(view, speed, pauses.count) : removePauses(view, null, [], [], (us) => `${count(pauses.count, "pause")} (${formatDuration(us)})`));
  const retakes = view ? retakeParts(view, pauses.count) : null;
  const rough = view && view.roughCutUs > 0 ? view : null;
  const removeAllRetakes = () => rough && removeRetakes(rough, (removedUs) => `${retakes ?? "Removed pauses"} (${formatDuration(removedUs)})`);
  const pauseText = view && (speed ? `Speed up ${count(pauses.count, "pause")} ${speed}x` : `Remove ${count(pauses.count, "pause")}`);
  const deleteRange = async (lo: number, hi: number) => {
    if (!view) return false;
    const picked = tokens.slice(lo, hi + 1);
    const words = picked.filter((t) => t.kind === "word");
    const hesitations = picked.filter((t) => t.kind === "hesitation").map((t) => t.i);
    const of = (kind: "pause" | "sped") => picked.filter((t) => t.kind === kind).map((t) => t.i);
    const done = words.length
      ? await cutWords(view, [[words[0].i, words[words.length - 1].i]], hesitations, describe(picked))
      : await removePauses(view, of("pause"), hesitations, of("sped"), describe(picked));
    // The playhead lands on the cut, where what followed the deleted words now starts.
    if (done) useEditor.getState().seek(done.startUs);
    return !!done;
  };

  const errorNote = error && (
    <p className="flex gap-1.5 text-[12px] text-danger" role="alert">
      <AlertCircle size={14} className="mt-px shrink-0" />
      {error}
    </p>
  );

  // Fetching takes a moment; showing nothing until then keeps the intro from flashing.
  if (!view && !error) return null;
  if (!view || (view.words.length === 0 && view.cuts.length === 0)) {
    const reading = busy && heard.length > 0;
    return (
      <div className="flex min-h-0 flex-1 flex-col">
        <div className={`flex flex-col gap-3.5 overflow-y-auto p-3.5 ${reading ? "shrink-0 [@media(max-height:820px)]:shrink" : ""} ${reading || chaptersOpen ? "above-another" : ""}`}>
          <p className="text-[12px] text-muted">Transcribe the timeline, then cut the video by deleting words.</p>
          <SpeechFields disabled={busy} online={online} />
          <OnlinePrice look={online} again={again} job={running} />
          {!busy && !blocker && <OnlineOffer look={online} again={again} />}
          {running ? (
            <SpeechJobCard job={running} />
          ) : (
            <span className="flex">
              {/* With every clip transcribed but no words, transcribing again may use another language. */}
              <Button variant="primary" className="flex-1" data-transcribe disabled={!!blocker || !view || !!stuck} disabledReason={blocker ?? (stuck && UNAVAILABLE[stuck.kind])} onClick={() => startSpeech(null, view?.untranscribed.length === 0)}>
                <ScrollText size={15} /> Transcribe timeline
              </Button>
            </span>
          )}
          {!running && <JobError job={last} />}
          {view && <UnavailableNotes view={view} project={project} busy={busy} />}
          {errorNote}
          {!reading && (
            <div className="flex gap-2 self-start">
              <ChaptersButton />
            </div>
          )}
        </div>
        {reading && <HeardText words={heard} />}
        <ChaptersBar />
      </div>
    );
  }

  return (
    // Where the actions, the suggestions and a few lines of words do not fit a small window, they scroll; Delete stays at the foot.
    <div className="no-scrollbar flex min-h-0 flex-1 flex-col [@media(max-height:820px)]:overflow-y-auto">
      <div className="flex shrink-0 flex-col gap-3 border-b border-white/[.07] p-3.5">
        {/* What the transcript is, on its own line; under it the actions that work from it, side by side. */}
        <div className="-my-1 flex items-center gap-2">
          <span className="tabular flex-1 whitespace-nowrap text-[12px] text-muted">{view.words.length} word{view.words.length === 1 ? "" : "s"}</span>
          <ChaptersButton />
          <SaveTranscriptButton />
        </div>
        <div className="flex flex-wrap gap-2">
          <SuggestZoomsButton state={zooms} blocker={cutBlocker ?? (busy ? "Wait for speech recognition to finish" : null)} />
          <SuggestBrollButton state={broll} blocker={busy ? "Wait for speech recognition to finish" : null} />
          <Button
            variant="secondary"
            className="h-7 px-2 text-[12px]"
            data-transcribe
            aria-label={`Transcribe again${price}`}
            title={blocker ?? (busy ? "Wait for speech recognition to finish" : `${againTitle}${price}`)}
            disabled={!!blocker || busy}
            onClick={() => void transcribeAgain(null, null, !online?.on)}
          >
            <RefreshCw size={13} /> Transcribe again
          </Button>
        </div>
        <UnavailableNotes view={view} project={project} busy={busy} />
        {missing > 0 && (
          <div className="flex items-center gap-1.5 text-[12px] text-fg" role="status">
            <AlertTriangle size={14} className="shrink-0 text-warn" />
            <span className="flex-1">
              {missing} clip{missing === 1 ? "" : "s"} not transcribed
            </span>
            <Button variant="primary" className="h-7 px-2.5" data-transcribe disabled={busy} disabledReason="Wait for speech recognition to finish" onClick={() => startSpeech(null)}>
              Transcribe
            </Button>
          </div>
        )}
        {!!price && <OnlinePrice look={online} again={again} job={running} />}
        {!busy && <OnlineOffer look={online} again={again} />}
        {running && <SpeechJobCard job={running} />}
        <CutSettings
          view={view}
          pauseButton={
            <Button
              className="h-7 px-2 text-[12px]"
              disabled={pauses.count === 0 || !!tightBlocker}
              disabledReason={tightBlocker ?? noPauses(view)}
              title={
                speed
                  ? `Play every pause over ${formatDuration(view.tightness.pauseUs)} ${speed}x faster, keeping its pitch, so the picture never jumps`
                  : `Shorten every pause to ${formatDuration(view.tightness.pauseUs)}`
              }
              onClick={removeAll}
            >
              {speed ? <Gauge size={14} /> : <Scissors size={14} />}{" "}
              {pauses.count > 0 ? `${pauseText} · ${formatDuration(speed ? pauses.us - pauses.us / speed : pauses.us)}` : speed ? "Speed up pauses" : "Remove pauses"}
            </Button>
          }
        >
          {/* With nothing left to remove, a line says so in place of a full-width button that could do nothing. */}
          {!rough && !retakesBlocker ? (
            <p role="status" className="flex h-8 items-center gap-1.5 text-[12px] text-muted">
              <Check size={14} className="shrink-0 text-ok" /> Nothing left to cut
            </p>
          ) : (
            <Button
              variant="primary"
              className="h-auto min-h-8 flex-wrap gap-y-0 py-1.5 [@media(max-height:820px)]:px-1.5 [@media(max-height:820px)]:text-[12px]"
              data-remove-retakes
              disabled={!rough || !!retakesBlocker}
              disabledReason={retakesBlocker ?? `No retakes, filler words, hesitations or pauses over ${formatDuration(view.tightness.pauseUs)}`}
              title={retakes ?? `Cut earlier attempts of repeated sentences, filler words and hesitations, and ${speed ? `speed up pauses ${speed}x` : "cut pauses"}`}
              onClick={removeAllRetakes}
            >
              <span className="inline-flex min-w-0 items-center gap-1.5 whitespace-normal">
                <Scissors size={15} className="shrink-0" /> {speed ? "Remove retakes, speed up pauses" : "Remove retakes and pauses"}
              </span>{" "}
              {rough && !retakesBlocker && (
                <span className="tabular font-normal opacity-80">{[count(rough.roughCuts, "cut"), count(rough.roughPauses, "pause"), formatDuration(rough.roughCutUs)].filter(Boolean).join(" · ")}</span>
              )}
            </Button>
          )}
        </CutSettings>
        <CutsRow cuts={view.cuts} />
        <KeepTracks project={project} />
        {!running && <JobError job={last} />}
        {errorNote}
      </div>
      <ZoomBar state={zooms} blocker={cutBlocker} />
      <BrollBar state={broll} blocker={null} />
      <ChaptersBar aboveText />
      <TranscriptText
        tokens={tokens}
        blocker={tightBlocker}
        onDelete={deleteRange}
        marks={zooms.zooms}
        captions={captions}
        takes={view.takes}
        onChoose={(g, k) => chooseTake(view, g, k)}
        onCorrect={(i, text, shown) => (view ? correctWord(view.key, i, text, shown) : Promise.resolve(false))}
      />
    </div>
  );
}
