import { useEffect } from "react";
import { Ban, MoveRight, ZoomIn, ZoomOut, type LucideIcon } from "lucide-react";
import { api, errorText } from "../../lib/api";
import { motionOf } from "../../lib/keyframes";
import { DEFAULT_MOTION_STRENGTH, MOTIONS, MOTION_STRENGTHS, motionEdits, motionSpan, ownKeyframes, replacedText, sentenceBlocker, sentenceRange } from "../../lib/motion";
import { useSpeech } from "../../lib/speech";
import { DEFAULT_CUT_LEVEL } from "../../lib/transcript";
import { editClip, undoAction, useEditor } from "../../lib/store";
import type { Clip, MotionKind, TimeRange } from "../../lib/types";
import { PresetTile, Section, Segmented } from "../ui";
import { useFold } from "./folds";

const ICONS: Record<MotionKind, LucideIcon> = { pushIn: ZoomIn, pullOut: ZoomOut, kenBurns: MoveRight };

type Over = "clip" | "sentence";
/** The strength of the motion shown last, for the next preset, also on another clip. */
let lastStrength = DEFAULT_MOTION_STRENGTH;

/** The rest of the sentence said at the playhead; or why there is none. */
async function restOfSentence(clip: Clip): Promise<TimeRange | string> {
  const { timeUs, snap } = useEditor.getState();
  const why = sentenceBlocker(clip, timeUs, snap!.project.canvas.fps);
  if (why) return why;
  try {
    return sentenceRange(clip, timeUs, await api.transcriptView(useSpeech.getState().cutLevel ?? DEFAULT_CUT_LEVEL));
  } catch (e) {
    return errorText(e);
  }
}

/**
 * Writes the motion as one undo step, or removes it with `kind` null. Keyframes of the user's own
 * are replaced, starting from the picture at the playhead, with a toast that offers Undo.
 */
async function applyMotion(clip: Clip, kind: MotionKind | null, strength: number, over: Over | TimeRange) {
  const { timeUs, toast } = useEditor.getState();
  let range: TimeRange | null = typeof over === "object" ? over : null;
  if (kind && over === "sentence") {
    const found = await restOfSentence(clip);
    if (typeof found === "string") {
      toast({ kind: "error", text: found });
      return;
    }
    range = found;
  }
  let own = 0;
  const done = await editClip(clip.id, (c, _track, project) => {
    own = ownKeyframes(c, project.canvas);
    const cmds = motionEdits(c, project.canvas, timeUs, kind, strength, range);
    return cmds.length > 0 ? cmds : null;
  });
  if (!done || own === 0) return;
  toast({ kind: "info", text: replacedText(own, kind), action: undoAction(done) });
}

/** The clip's thumbnail moving as the preset moves the picture, and its direction in a corner chip, which tells the tiles apart while still. */
function MotionPreview({ kind, icon: Icon, thumb }: { kind: MotionKind; icon: LucideIcon; thumb: string | null }) {
  return (
    <>
      <span
        className={`pv m-${kind} absolute inset-0 bg-clip-video bg-cover bg-center`}
        style={{ animationName: kind === "pullOut" ? "m-pullOut" : "m-pushIn", ...(thumb ? { backgroundImage: `url(${thumb})` } : {}) }}
      />
      <span className="absolute bottom-1 right-1 flex h-4 w-4 items-center justify-center rounded-[4px] bg-black/60 text-fg">
        <Icon size={11} />
      </span>
    </>
  );
}

export function MotionSection({ clip }: { clip: Clip }) {
  const canvas = useEditor((s) => s.snap!.project.canvas);
  const thumb = useEditor((s) => (clip.content.type === "media" ? (s.thumbs[clip.content.assetId] ?? null) : null));
  const motion = motionOf(clip, canvas);
  const ks = clip.keyframes;
  // The section shows the clip's motion; changing the strength or the range rewrites it. A new
  // preset runs over the whole clip at the strength shown last.
  const strength = motion?.strength ?? lastStrength;
  const span = motion && motionSpan(clip);
  const over: Over = span?.part ? "sentence" : "clip";
  const kept = span?.range ?? null;
  // Another preset keeps the range of the motion it replaces.
  const range = kept ?? "clip";
  const shown = motion?.strength;
  useEffect(() => {
    if (shown !== undefined) lastStrength = shown;
  }, [shown]);

  const fold = useFold("motion", motion ? `${MOTIONS.find((m) => m.kind === motion.kind)?.label ?? "Motion"} · ${Math.round(motion.strength * 100)}%` : "None", !!motion);

  return (
    <Section title="Motion" fold={fold}>
      <div className="grid grid-cols-4 gap-2">
        <PresetTile label="None" selected={ks.length === 0} title="No motion" onClick={() => applyMotion(clip, null, strength, range)}>
          <span className="absolute inset-0 flex items-center justify-center text-muted">
            <Ban size={18} />
          </span>
        </PresetTile>
        {MOTIONS.map((m) => (
          <PresetTile key={m.kind} label={m.label} title={m.title} selected={motion?.kind === m.kind} onClick={() => applyMotion(clip, m.kind, strength, range)}>
            <MotionPreview kind={m.kind} icon={ICONS[m.kind]} thumb={thumb} />
          </PresetTile>
        ))}
      </div>
      <div className="flex flex-col gap-0.5">
        <span className="text-[12px] leading-4 text-muted">Strength</span>
        <Segmented
          label="Motion strength"
          disabled={!motion}
          disabledReason="Pick a motion first"
          value={MOTION_STRENGTHS.find((s) => Math.abs(s - strength) < 1e-3) ?? null}
          onChange={(s) => motion && kept && s !== motion.strength && applyMotion(clip, motion.kind, s, kept)}
          options={MOTION_STRENGTHS.map((s) => ({ id: s, label: `${Math.round(s * 100)}%`, title: `Zoom ${Math.round(s * 100)}%` }))}
        />
      </div>
      <div className="flex flex-col gap-0.5">
        <span className="text-[12px] leading-4 text-muted">Range</span>
        <Segmented
          label="Motion range"
          disabled={!motion}
          disabledReason="Pick a motion first"
          value={over}
          onChange={(o) => motion && (o !== over || o === "sentence") && applyMotion(clip, motion.kind, motion.strength, o)}
          options={[
            { id: "clip", label: "Whole clip", title: "Over the whole clip" },
            { id: "sentence", label: "Rest of sentence", title: "From the playhead to the end of the sentence said there" },
          ]}
        />
      </div>
    </Section>
  );
}
