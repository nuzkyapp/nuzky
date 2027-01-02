import { Captions, Check, Languages, RefreshCw, ScanFace, SlidersHorizontal } from "lucide-react";
import { useRef, useState } from "react";
import { checkFaces, useFaces } from "../../lib/faces";
import { useFollow } from "../../lib/follow";
import { useReframe } from "../../lib/reframe";
import { isLook, scaleStyle } from "../../lib/presets";
import { translateCaptions } from "../../lib/agent";
import { useOnlineLook } from "../../lib/onlineSpeech";
import { PHRASE_WORDS, startSpeech, useSpeech } from "../../lib/speech";
import { type CaptionLook, builtInStyles, forTrack } from "../../lib/textStyle";
import { AUTO, languageName, speaks, speechBlocker } from "../../lib/transcript";
import { MAIN_TRACK, isCaptionTrack, isSpeechCaptionTrack, presetOver, useCanvasUnit, useEditor } from "../../lib/store";
import type { CaptionPreset, Clip, Track } from "../../lib/types";
import { CaptionLanguages, useSpeechLanguage, useTranslateBlocked } from "./CaptionLanguages";
import { MyStyles, StyleTile, useGenerateSource, useMyStyles, type Tile } from "../inspector/CaptionStyles";
import { useTeamStyles, useVideoTeam } from "../../lib/teamItems";
import { TeamStyles } from "../team/TeamLooks";
import { showCaptionText } from "../inspector/Inspector";
import { showInspector } from "../../lib/dock";
import { useShortWindow } from "../../lib/layout";
import { useToastsAbove } from "../Toasts";
import { Button, LockReason, PictureGrid, Segmented, useLockReason } from "../ui";
import { OnlineOffer, OnlinePrice } from "./OnlineSpeech";
import { JobError, SpeechFields, SpeechJobCard, useSpeechJobs } from "./SpeechControls";

const WORDS = [
  { id: 0, label: "Auto", title: "As the captions there, or what suits the video: short phrases on a vertical one, longer lines on a wide one" },
  { id: 1, label: "1", title: "One word at a time" },
  { id: 2, label: "2", title: "Up to two words, at most 15 characters" },
  { id: 3, label: "3", title: "Up to three words, at most 18 characters" },
  { id: PHRASE_WORDS, label: "Phrases", title: "Whole phrases" },
];

const LINES = [
  { id: 0, label: "Auto", title: "One line on a wide video, up to two on others" },
  { id: 1, label: "1", title: "Every caption on one line: longer ones split into more captions" },
  { id: 2, label: "2", title: "At most two lines" },
  { id: 3, label: "3", title: "At most three lines" },
];

const BUSY = "Wait for speech recognition to finish";

const clips = (n: number) => `${n} ${n === 1 ? "clip" : "clips"}`;

/**
 * The selected video clips and clips of the user's own sound files, such as a voice-over, off the captions track, which
 * Generate can caption alone, as their ids joined by spaces.
 */
function useSelectedClips(): string {
  return useEditor((s) => {
    const project = s.snap?.project;
    if (!project) return "";
    return project.tracks
      .filter((t) => !isCaptionTrack(t))
      .flatMap((t) => t.clips)
      .filter((c) => {
        const media = c.content;
        return (
          s.selection.includes(c.id) &&
          media.type === "media" &&
          project.assets.some((a) => a.id === media.assetId && (a.kind === "video" || (a.kind === "audio" && speaks(a))))
        );
      })
      .map((c) => c.id)
      .join(" ");
  });
}

/** How many captions start over the clips `ids`, the ones captions made for them replace. */
const useCaptionsOver = (ids: string[]) =>
  useEditor((s) => {
    const tracks = s.snap?.project.tracks ?? [];
    const ranges = tracks.flatMap((t) => t.clips).filter((c) => ids.includes(c.id));
    const over = (c: Clip) => ranges.some((r) => r.startUs <= c.startUs && c.startUs < r.startUs + r.durationUs);
    return tracks.filter(isSpeechCaptionTrack).flatMap((t) => t.clips).filter(over).length;
  });

/**
 * The captions of `track` and the look regenerating keeps: the selected caption's, else the first one's.
 * Null without captions.
 */
function useCaptions(track: Track | undefined): { clips: Clip[]; look: CaptionLook } | null {
  const clips = track?.clips;
  const selected = useEditor((s) => clips?.find((c) => s.selection.includes(c.id)));
  const clip = selected ?? clips?.[0];
  if (!clips || clip?.content.type !== "text") return null;
  return { clips, look: { style: clip.content.style, animIn: clip.animIn ?? null, animOut: clip.animOut ?? null } };
}

const FIND_OVER_FACES = "Find text over faces";

export function CaptionsTab() {
  const short = useShortWindow();
  const footer = useRef<HTMLDivElement>(null);
  useToastsAbove(footer);
  const lock = useLockReason();
  const captionWords = useSpeech((s) => s.captionWords);
  const language = useSpeech((s) => s.language);
  const epoch = useEditor((s) => s.snap?.sessionEpoch ?? null);
  const unit = useCanvasUnit();
  // A project made from a template waits with the captions of the template until a style is picked here.
  const ofTemplate = useEditor((s) => s.snap?.project.captionLook);
  const chosen = useSpeech((s) => s.captionLook);
  const picks = useSpeech((s) => s.captionLookFor === epoch);
  const pending: CaptionLook = ofTemplate && !picks ? { style: scaleStyle(ofTemplate.style, 1 / unit), animIn: ofTemplate.animIn ?? null, animOut: ofTemplate.animOut ?? null } : chosen;
  const tracks = useEditor((s) => s.snap?.project.tracks);
  const speech = tracks?.find(isSpeechCaptionTrack);
  const translations = tracks?.filter((t) => isCaptionTrack(t) && !!t.translation) ?? [];
  // The captions the tab is about, whose style Edit style shows: the speech's unless a translation was picked.
  const [picked, setPicked] = useState<string | null>(null);
  const translation = translations.find((t) => t.id === picked);
  const editing = translation ?? speech;
  const spoken = useSpeechLanguage(speech);
  const captions = useCaptions(editing);
  const onTimeline = captions?.look ?? null;
  const { running, last } = useSpeechJobs("captions");
  const blocker = useEditor((s) => (s.snap ? speechBlocker(s.snap.project) : null));
  const hasCaptions = onTimeline !== null;
  // The look Generate gives: that of the captions on the timeline, or the one waiting, made for 1080p like a preset.
  const shown = onTimeline ?? { ...pending, style: scaleStyle(pending.style, unit) };
  const lines = useSpeech((s) => s.captionLines) ?? shown.style.maxLines ?? 0;
  const look = { ...shown, style: { ...shown.style, maxLines: lines || null } };
  const mine = useMyStyles();
  const team = useVideoTeam();
  const teamStyles = useTeamStyles(team);
  const busy = !!running;
  const faceBlocker = useEditor((s) =>
    s.snap?.project.tracks.some((t) => !t.hidden && t.clips.length > 0 && (t.kind === "text" || (t.kind === "video" && t.id !== MAIN_TRACK)))
      ? null
      : "Add captions, a text, a sticker or a graphic first",
  );
  const checking = useFaces((s) => !!s.job);
  const reframing = useReframe((s) => !!s.job);
  const following = useFollow((s) => !!s.job);

  // Captions go over the selected videos unless Whole video was picked since the selection last changed.
  const selected = useSelectedClips();
  const whole = useSpeech((s) => s.captionsWhole);
  const ids = selected && !whole ? selected.split(" ") : [];
  const replaced = useCaptionsOver(ids);
  const online = useOnlineLook(ids.length > 0 ? ids : null);
  const remake = ids.length > 0 ? replaced > 0 : hasCaptions;

  // Regenerating keeps the look of the captions already there, edits included.
  const start = () => startSpeech(look, false, ids.length > 0 ? ids : null);
  // With captions there, re-transcribe in the language chosen now and rebuild them over the same look.
  const retry = () => void startSpeech(look, true, ids.length > 0 ? ids : null);
  const name = language !== AUTO ? languageName(language) : "";
  const retryLabel = language !== AUTO && name ? `Transcribe again in ${name}` : "Transcribe again";
  // Before there are captions, a style is the look waiting for Generate; a style without its own font or case keeps the one waiting.
  const choose = (preset: CaptionPreset) =>
    useSpeech.setState({ captionLookFor: epoch, captionLook: { style: presetOver(preset.style, pending.style, 1), animIn: preset.animIn ?? null, animOut: preset.animOut ?? null } });
  const generated = useGenerateSource(ids.length > 0 ? ids : null);
  // What Generate would give the captions after a click on the tile: the style over the look waiting, for this canvas.
  const tile: Tile = (preset, own) => (
    <StyleTile
      key={preset.name}
      preset={preset}
      source={generated({ style: { ...scaleStyle(presetOver(preset.style, pending.style, 1), unit), maxLines: lines || null }, animIn: preset.animIn ?? null, animOut: preset.animOut ?? null })}
      current={isLook(preset, pending.style, pending.animIn, pending.animOut)}
      disabled={busy || !!lock}
      title={lock ?? (busy ? BUSY : `Use ${preset.name} for new captions`)}
      onApply={() => choose(preset)}
      own={own}
    />
  );
  const heading = translations.length > 0 && editing ? `Style · ${editing.translation ? languageName(editing.translation) : (spoken ?? "Captions")}` : "Style";

  const making = !translation && !running;
  const again = () => void startSpeech(hasCaptions || ids.length > 0 ? look : null, true, ids.length > 0 ? ids : null);
  const weak = !!online?.short?.made;
  const offer = !busy && !blocker && <OnlineOffer look={online} again={again} remakes={hasCaptions} clipIds={ids.length > 0 ? ids : null} />;
  const main = translation ? (
    <TranslateAgain language={translation.translation ?? ""} />
  ) : running ? (
    <SpeechJobCard job={running} />
  ) : (
    <span className="flex">
      {/* Prominent until there are captions to replace; replacing them is then a secondary action. */}
      <Button variant={remake ? "secondary" : "primary"} className="min-w-0 flex-1" data-generate-captions disabled={!!blocker} disabledReason={blocker ?? undefined} onClick={start}>
        <Captions size={15} className="shrink-0" /> {remake ? "Regenerate captions" : "Generate captions"}
        {ids.length > 0 && !short && ` for ${clips(ids.length)}`}
      </Button>
    </span>
  );
  const faces = (
    <Button
      variant="plain"
      className={short ? "w-8 shrink-0 px-0" : "text-[12px]"}
      data-check-faces
      aria-label={short ? FIND_OVER_FACES : undefined}
      title={short ? FIND_OVER_FACES : undefined}
      disabled={!!faceBlocker || checking || reframing || following || busy}
      disabledReason={faceBlocker ?? (checking ? "Looking for faces" : reframing ? "Wait for the reframe to finish" : following ? "Wait for Follow to finish" : BUSY)}
      onClick={() => void checkFaces()}
    >
      <ScanFace size={short ? 16 : 14} /> {!short && FIND_OVER_FACES}
    </Button>
  );

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="scroll-shown flex min-h-0 flex-1 flex-col gap-3.5 overflow-y-auto p-3.5 pb-6">
        {weak && !translation && offer}
        {speech && <CaptionLanguages speech={speech} language={spoken} translations={translations} editing={editing?.id ?? speech.id} onEdit={(id) => setPicked(id === speech.id ? null : id)} />}
        {!translation && (
          <>
            <SpeechFields disabled={busy} online={online} />
            {!weak && offer}
            <div className="flex flex-col gap-1.5">
              <span className="truncate text-[12px] text-muted" title={hasCaptions ? "Applies when you regenerate" : undefined}>
                Words per caption
              </span>
              <Segmented label="Words per caption" value={captionWords} onChange={(n) => useSpeech.setState({ captionWords: n })} options={WORDS} disabled={busy} disabledReason={BUSY} />
            </div>
            <div className="flex flex-col gap-1.5">
              <span className="truncate text-[12px] text-muted" title={hasCaptions ? "Applies when you regenerate" : undefined}>
                Lines
              </span>
              <Segmented label="Lines" value={lines} onChange={(n) => useSpeech.setState({ captionLines: n })} options={LINES} disabled={busy} disabledReason={BUSY} />
            </div>
          </>
        )}
        {captions && editing ? (
          // Captions on the timeline are styled in the inspector, the one place for their look.
          <div className="flex flex-col gap-1.5">
            <div className="flex min-w-0 items-baseline justify-between gap-2">
              <h3 className="shrink-0 text-[13px] font-semibold text-fg">{heading}</h3>
              <span className="truncate text-[12px] text-muted" data-caption-look>
                {lookName(captions.clips, !!translation, [...teamStyles.flatMap(({ preset }) => preset ?? []), ...mine.styles], unit) ?? "Custom"}
              </span>
            </div>
            {/* It only selects a caption, so it works while the AI edits. */}
            <LockReason.Provider value={null}>
              <span className="flex">
                <Button className="flex-1" data-edit-caption-style onClick={() => editStyle(editing)}>
                  <SlidersHorizontal size={14} /> Edit style in the inspector
                </Button>
              </span>
            </LockReason.Provider>
          </div>
        ) : (
          !translation && (
            <>
              {team && (
                <>
                  <TeamStyles team={team} tile={(preset) => tile(preset)} use={(preset) => ({ label: "Use for new captions", icon: <Check size={14} />, run: () => choose(preset), disabled: lock ?? (busy ? BUSY : null) })} />
                  <MyStyles look={pending} mine={mine} tile={tile} team={team} />
                </>
              )}
              <div className="flex flex-col gap-1.5">
                <h3 className="text-[13px] font-semibold text-fg">{team ? "Built in" : heading}</h3>
                <PictureGrid>{builtInStyles(false).map((s) => tile(s))}</PictureGrid>
              </div>
              {!team && <MyStyles look={pending} mine={mine} tile={tile} />}
            </>
          )
        )}
      </div>
      {/* Below the choices, in view however many styles there are. */}
      <div ref={footer} className="flex shrink-0 flex-col gap-2 border-t border-white/[.1] bg-panel p-3.5 [@media(max-height:720px)]:py-2.5">
        {making && selected && (
          <div className="flex flex-col gap-1.5">
            {!short && <span className="text-[12px] text-muted">Make captions for</span>}
            <Segmented
              label="Make captions for"
              value={ids.length > 0 ? "selected" : "whole"}
              onChange={(id) => useSpeech.setState({ captionsWhole: id === "whole" })}
              options={[
                { id: "whole", label: "Whole video" },
                { id: "selected", label: `${clips(selected.split(" ").length)} selected` },
              ]}
            />
          </div>
        )}
        {!translation && !blocker && <OnlinePrice look={online} again={again} job={running} />}
        {short ? (
          <div className="flex items-center gap-2 *:first:min-w-0 *:first:flex-1">
            {main}
            {faces}
          </div>
        ) : (
          main
        )}
        {remake && !translation && !online?.on && (
          <Button
            variant="secondary"
            className="h-7 w-full text-[12px]"
            disabled={!!blocker || busy}
            disabledReason={blocker ?? (busy ? BUSY : undefined)}
            onClick={retry}
          >
            <RefreshCw size={13} /> {retryLabel}
          </Button>
        )}
        {making && replaced > 0 && <span className="text-[12px] text-muted">{`Replaces the ${replaced === 1 ? "caption" : `${replaced} captions`} over them`}</span>}
        {!running && <JobError job={last} />}
        {!short && faces}
      </div>
    </div>
  );
}

/** The name of the style every caption of `clips` has, built in, the team's or the user's own, or null. */
function lookName(clips: Clip[], translation: boolean, own: CaptionPreset[], unit: number) {
  const has = (p: CaptionPreset) => clips.every((c) => c.content.type === "text" && isLook(p, c.content.style, c.animIn, c.animOut, unit));
  return builtInStyles(translation).find((p) => has(forTrack(p, translation, false)))?.name ?? own.find((p) => has(forTrack(p, translation, true)))?.name ?? null;
}

/**
 * Shows the captions of `track` in the inspector: selects the caption at the playhead, else the next one, moving the
 * playhead to it so the preview shows it, with its Style section in view and the keyboard on its Font.
 */
function editStyle(track: Track) {
  const { timeUs, seek, select } = useEditor.getState();
  const on = track.clips.find((c) => c.startUs <= timeUs && timeUs < c.startUs + c.durationUs);
  const caption = on ?? track.clips.find((c) => c.startUs >= timeUs) ?? track.clips[track.clips.length - 1];
  if (!caption) return;
  if (!on) seek(caption.startUs);
  showInspector();
  showCaptionText();
  select([caption.id]);
  window.setTimeout(() => {
    // The Style section from its heading, with the keyboard on Font right under it, so both stay in view.
    const section = document.querySelector("aside[aria-label=Inspector] [data-style-tile]")?.closest("section");
    const pane = section?.parentElement?.closest<HTMLElement>(".overflow-y-scroll");
    if (section && pane) pane.scrollTop += section.getBoundingClientRect().top - pane.getBoundingClientRect().top;
    section?.querySelector<HTMLElement>('button[aria-label^="Font:"]')?.focus({ preventScroll: true });
  }, 0);
}

/** Translates the speech captions again into the language of the translation picked, replacing it. */
function TranslateAgain({ language }: { language: string }) {
  const blocked = useTranslateBlocked();
  const name = languageName(language);
  return (
    <>
      <span className="flex">
        <Button
          className="flex-1"
          data-translate-again
          title={`Replaces your edits of the ${name} captions. Undo brings them back.`}
          disabled={!!blocked}
          disabledReason={blocked ?? undefined}
          onClick={() => translateCaptions(language)}
        >
          <Languages size={15} /> Translate again with AI
        </Button>
      </span>
      {/* On a short window the styles need the room; the button's tooltip still says it. */}
      <span className="text-[12px] text-muted [@media(max-height:720px)]:hidden">{`Replaces your edits of the ${name} captions. Undo brings them back.`}</span>
    </>
  );
}
