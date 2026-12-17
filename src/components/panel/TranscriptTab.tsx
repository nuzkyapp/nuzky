import { useMemo, useState } from "react";
import { AlertCircle, AlertTriangle, Check, ChevronDown, Clock, Copy, Download, FileText, GalleryVerticalEnd, RefreshCw, RotateCcw, ScrollText, Scissors } from "lucide-react";
import {
  CUT_KINDS,
  copyTranscript,
  correctWord,
  cutCount,
  cutWords,
  removePauses,
  removeRetakes,
  restoreCuts,
  saveTranscript,
  setShowCuts,
  speechBlocker,
  startSpeech,
  tokenCounts,
  tokenize,
  useSpeech,
  useTranscriptView,
  type Token,
} from "../../lib/speech";
import { captionWordsIn } from "../../lib/keywords";
import { offersReels, openReels } from "../../lib/reels";
import { useEditor } from "../../lib/store";
import { US, formatDuration } from "../../lib/time";
import type { Clip, Project, TranscriptCutView, TranscriptView } from "../../lib/types";
import { Button, Checkbox, IconButton, Menu, NumberInput, type MenuEntry } from "../ui";
import { JobError, SpeechFields, SpeechJobCard, useSpeechJobs } from "./SpeechControls";
import { TranscriptText } from "./TranscriptText";
import { SuggestZoomsButton, ZoomBar, useZoomSuggestions } from "./TranscriptZooms";
import { BrollBar, SuggestBrollButton, useBrollSuggestions } from "./TranscriptBroll";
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
          title="Checked: this track is not cut and keeps playing across cuts. Unchecked: it is cut together with the video."
          onChange={(v) => useEditor.getState().edit({ type: "updateTrack", trackId: t.id, keepInPlace: v })}
        />
      ))}
    </div>
  );
}

/** Clips on the timeline that play the sound of media without a transcript. */
function missingClips(project: Project, untranscribed: string[]): number {
  return project.tracks
    .filter((t) => !t.muted)
    .flatMap((t) => t.clips)
    .filter((c) => c.content.type === "media" && c.content.volume > 0 && untranscribed.includes(c.content.assetId)).length;
}

const count = (n: number, what: string) => (n > 0 ? `${n} ${what}${n === 1 ? "" : "s"}` : null);

/** "3 words (1.2 s)", or the pauses and hesitations when no word is included: "1 pause, 1 hesitation (0.9 s)". */
const describe = (tokens: Token[]) => (removedUs: number) => `${tokenCounts(tokens)} (${formatDuration(removedUs)})`;

const total = (tokens: Token[]) => tokens.reduce((s, t) => s + t.endUs - t.startUs, 0);

/** What removing retakes cuts, "2 retakes, 3 filler words, 1 hesitation and pauses over 0.5 s", or null when nothing. */
function retakeParts(view: TranscriptView, pauses: number, pauseUs: number): string | null {
  const parts = [
    count(view.retakes, "retake"),
    count(view.fillers, "filler word"),
    count(view.hesitations.length, "hesitation"),
    pauses > 0 ? `pauses over ${formatDuration(pauseUs)}` : null,
  ].filter((p) => p !== null);
  return parts.length ? parts.slice(0, -1).join(", ") + (parts.length > 1 ? " and " : "") + parts[parts.length - 1] : null;
}

/** Reels from a long video, for a recording long enough to hold several. */
function ReelsButton({ project, className = "" }: { project: Project; className?: string }) {
  if (!offersReels(project)) return null;
  return (
    <Button className={`h-7 px-2 text-[12px] ${className}`} title="Reels from a long video: your AI finds moments that work on their own, you pick and make them" onClick={openReels}>
      <GalleryVerticalEnd size={14} /> Reels…
    </Button>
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

/** "3 retakes (5.1 s)": how many cuts and the time they bring back. */
const cutsText = (cuts: TranscriptCutView[], kind: TranscriptCutView["kind"] | null) =>
  `${cutCount(cuts.length, kind)} (${formatDuration(cuts.reduce((s, c) => s + c.durationUs, 0))})`;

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
  const pauseUs = useSpeech((s) => s.pauseUs);
  const { view, error } = useTranscriptView();
  const { running, last } = useSpeechJobs("transcript");
  const blocker = speechBlocker(project);
  const showCuts = useSpeech((s) => s.showCuts);
  const tokens = useMemo(() => (view ? tokenize(view, showCuts) : []), [view, showCuts]);
  const tracks = project.tracks;
  const captions = useMemo(() => captionWordsIn(tracks, tokens.map((t) => (t.kind === "word" ? t : { startUs: 0, endUs: 0 }))), [tracks, tokens]);
  const pauses = tokens.filter((t) => t.kind === "pause");
  const missing = view ? missingClips(project, view.untranscribed) : 0;
  const cutBlocker = missing > 0 ? "Transcribe the remaining clips first" : null;
  // Hesitations are heard in the sound; cutting before it is prepared would leave them in.
  const preparing = useEditor((s) => Object.entries(s.jobs).some(([id, j]) => id.startsWith("audio:") && j.status === "running"));
  const retakesBlocker = cutBlocker ?? (preparing ? "Wait until the sound is prepared" : null);
  const busy = !!running;
  const zooms = useZoomSuggestions(view);
  const broll = useBrollSuggestions(view);

  const removeAll = () => view && removePauses(view.key, pauseUs, null, [], describe(pauses));
  const retakes = view ? retakeParts(view, pauses.length, pauseUs) : null;
  const removeAllRetakes = () => view && retakes && removeRetakes(view.key, pauseUs, (removedUs) => `${retakes} (${formatDuration(removedUs)})`);
  const deleteRange = async (lo: number, hi: number) => {
    if (!view) return false;
    const picked = tokens.slice(lo, hi + 1);
    const words = picked.filter((t) => t.kind === "word");
    const hesitations = picked.filter((t) => t.kind === "hesitation").map((t) => t.i);
    const done = words.length
      ? await cutWords(view.key, [[words[0].i, words[words.length - 1].i]], hesitations, describe(picked))
      : await removePauses(view.key, pauseUs, picked.filter((t) => t.kind === "pause").map((t) => t.i), hesitations, describe(picked));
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
  if (!view || (view.words.length === 0 && view.cuts.length === 0))
    return (
      <div className="flex min-h-0 flex-1 flex-col">
        <div className="flex flex-col gap-3.5 overflow-y-auto p-3.5">
          <p className="text-[12px] text-muted">Transcribe the timeline, then cut the video by deleting words.</p>
          <SpeechFields disabled={busy} />
          {running ? (
            <SpeechJobCard job={running} />
          ) : (
            <span className="flex">
              {/* With every clip transcribed but no words, transcribing again may use another language. */}
              <Button variant="primary" className="flex-1" data-transcribe disabled={!!blocker || !view} disabledReason={blocker ?? undefined} onClick={() => startSpeech(null, view?.untranscribed.length === 0)}>
                <ScrollText size={15} /> Transcribe timeline
              </Button>
            </span>
          )}
          {!running && <JobError job={last} />}
          {errorNote}
          <div className="flex gap-2 self-start">
            <ReelsButton project={project} />
            <ChaptersButton />
          </div>
        </div>
        <ChaptersBar />
      </div>
    );

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex shrink-0 flex-col gap-3 border-b border-white/[.07] p-3.5">
        {/* What the transcript is, on its own line; under it the actions that work from it, side by side. */}
        <div className="-my-1 flex items-center gap-2">
          <span className="tabular flex-1 whitespace-nowrap text-[12px] text-muted">{view.words.length} word{view.words.length === 1 ? "" : "s"}</span>
          <ChaptersButton />
          <SaveTranscriptButton />
          <IconButton label={blocker ?? (busy ? "Wait for speech recognition to finish" : "Transcribe again")} className="h-6 w-6" disabled={!!blocker || busy} onClick={() => startSpeech(null, true)} data-transcribe>
            <RefreshCw size={13} />
          </IconButton>
        </div>
        <div className="flex gap-2 [&>*]:min-w-0 [&>*]:flex-1">
          <ReelsButton project={project} />
          <SuggestZoomsButton state={zooms} blocker={cutBlocker ?? (busy ? "Wait for speech recognition to finish" : null)} />
          <SuggestBrollButton state={broll} blocker={busy ? "Wait for speech recognition to finish" : null} />
        </div>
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
        {running && <SpeechJobCard job={running} />}
        <div className="flex flex-wrap items-center gap-1.5">
          <span className="whitespace-nowrap text-[12px] text-muted">Pauses over</span>
          <NumberInput label="Shortest pause to show" value={pauseUs / US} min={0.1} max={5} step={0.1} format={(v) => v.toFixed(1)} onChange={(v) => useSpeech.setState({ pauseUs: Math.round(v * US) })} className="w-11" />
          <span className="text-[12px] text-muted">s</span>
          <Button
            className="ml-auto h-7 px-2 text-[12px]"
            disabled={pauses.length === 0 || !!cutBlocker}
            disabledReason={cutBlocker ?? `No pauses longer than ${formatDuration(pauseUs)}`}
            title={`Shorten every pause to ${formatDuration(pauseUs)}`}
            onClick={removeAll}
          >
            <Scissors size={14} /> {pauses.length > 0 ? `Remove ${pauses.length} pause${pauses.length === 1 ? "" : "s"} · ${formatDuration(total(pauses))}` : "Remove pauses"}
          </Button>
        </div>
        {/* With nothing left to remove, a line says so in place of a full-width button that could do nothing. */}
        {!retakes && !retakesBlocker ? (
          <p role="status" className="flex h-8 items-center gap-1.5 text-[12px] text-muted">
            <Check size={14} className="shrink-0 text-ok" /> Nothing left to cut
          </p>
        ) : (
          <Button
            variant="primary"
            data-remove-retakes
            disabled={!retakes || !!retakesBlocker}
            disabledReason={retakesBlocker ?? `No retakes, filler words, hesitations or pauses over ${formatDuration(pauseUs)}`}
            title={`Cut earlier attempts of repeated sentences, filler words, hesitations and pauses over ${formatDuration(pauseUs)}`}
            onClick={removeAllRetakes}
          >
            <Scissors size={15} /> Remove retakes and pauses
          </Button>
        )}
        <CutsRow cuts={view.cuts} />
        <KeepTracks project={project} />
        {!running && <JobError job={last} />}
        {errorNote}
      </div>
      <ZoomBar state={zooms} blocker={cutBlocker} />
      <BrollBar state={broll} blocker={null} />
      <ChaptersBar />
      <TranscriptText
        tokens={tokens}
        blocker={cutBlocker}
        onDelete={deleteRange}
        marks={zooms.zooms}
        captions={captions}
        onCorrect={(i, text, shown) => (view ? correctWord(view.key, i, text, shown) : Promise.resolve(false))}
      />
    </div>
  );
}
