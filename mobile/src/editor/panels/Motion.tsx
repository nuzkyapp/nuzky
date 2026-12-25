import { Ban, MoveRight, ZoomIn, ZoomOut } from 'lucide-react-native';
import { useState } from 'react';

import { motionOf } from '../../../../src/lib/keyframes';
import {
  DEFAULT_MOTION_STRENGTH,
  MOTIONS,
  MOTION_STRENGTHS,
  motionEdits,
  motionSpan,
  ownKeyframes,
  replacedText,
  sentenceBlocker,
  sentenceRange,
} from '../../../../src/lib/motion';
import { findClip } from '../../../../src/lib/project';
import type { MotionKind, TimeRange } from '../../../../src/lib/types';
import { edit, fail, playhead, sessionEpoch, useEngine } from '../../engine';
import { sayDone } from '../../Messages';
import { readTranscript } from '../../transcript';
import type { Project } from '../../types';
import { undoOffer } from '../clipActions';
import { Dimmed, Tiles, type Tile } from '../controls';
import { ChipRow } from '../parts';
import { useLock, type Item } from '../state';
import { ToolPanel } from '../ToolPanel';

const ICONS = { pushIn: ZoomIn, pullOut: ZoomOut, kenBurns: MoveRight };

const TILES: Tile<MotionKind | null>[] = [
  { id: null, label: 'None', draw: (tint) => <Ban size={20} color={tint} /> },
  ...MOTIONS.map(({ kind, label }) => {
    const Icon = ICONS[kind];
    return { id: kind, label, draw: (tint: string) => <Icon size={20} color={tint} /> };
  }),
];

const STRENGTHS = MOTION_STRENGTHS.map((s) => ({ id: s, label: `${Math.round(s * 100)} %` }));

type Over = 'clip' | 'sentence';

const RANGES: { id: Over; label: string }[] = [
  { id: 'clip', label: 'Whole clip' },
  { id: 'sentence', label: 'Rest of sentence' },
];

/** The strength of the motion set last, for the next one, also on another clip. */
let lastStrength = DEFAULT_MOTION_STRENGTH;

/** The clip as it is now, in the project `epoch` names; null once either is gone. */
function current(clipId: string, epoch: string | undefined) {
  const project = epoch === sessionEpoch() ? useEngine.getState().snapshot?.project : undefined;
  const clip = project && findClip(project, clipId)?.clip;
  return project && clip ? { project, clip } : null;
}

/** The rest of the sentence said at the playhead; throws why there is none. */
async function restOfSentence(clipId: string, epoch: string | undefined, tUs: number) {
  const now = current(clipId, epoch);
  const why = now && sentenceBlocker(now.clip, tUs, now.project.canvas.fps);
  if (why) throw new Error(why);
  const view = await readTranscript();
  const then = current(clipId, epoch);
  const range = then && sentenceRange(then.clip, tUs, view);
  if (typeof range === 'string') throw new Error(range);
  return range;
}

/**
 * Writes the motion as one undo step, or with `kind` null takes it off. Keyframes of the user's own are replaced,
 * starting from the picture at the playhead, and a message says so with Undo.
 */
async function applyMotion(clipId: string, kind: MotionKind | null, strength: number, over: Over | TimeRange) {
  const epoch = sessionEpoch();
  const tUs = playhead();
  const range = typeof over === 'object' ? over : over === 'sentence' ? await restOfSentence(clipId, epoch, tUs) : null;
  const now = current(clipId, epoch);
  if (!now || (over === 'sentence' && !range)) return;
  const { canvas } = now.project;
  const own = ownKeyframes(now.clip, canvas);
  const cmds = motionEdits(now.clip, canvas, tUs, kind, strength, range);
  if (cmds.length === 0) return;
  const done = await edit(cmds);
  if (own > 0) sayDone(replacedText(own, kind), done, undoOffer(done));
}

/** A slow camera move over the clip or the rest of a sentence, written as two keyframes. */
export function MotionPanel({ project, item }: { project: Project; item: Item }) {
  const lock = useLock();
  const { clip } = item;
  const [busy, setBusy] = useState(false);
  const motion = motionOf(clip, project.canvas);
  if (motion) lastStrength = motion.strength;
  const strength = motion?.strength ?? lastStrength;
  const span = motion && motionSpan(clip);
  const over: Over = span?.part ? 'sentence' : 'clip';
  const kept = span?.range ?? 'clip';
  const apply = (kind: MotionKind | null, strength: number, range: Over | TimeRange) => {
    if (busy) return;
    setBusy(true);
    applyMotion(clip.id, kind, strength, range)
      .catch(fail)
      .finally(() => setBusy(false));
  };
  const count = clip.keyframes.length;
  const value = motion ? motion.kind : count === 0 ? null : undefined;
  const why = lock ?? (motion ? null : 'Pick a motion first.');
  return (
    <ToolPanel title="Motion" detail={value === undefined ? `Replaces ${count} ${count === 1 ? 'keyframe' : 'keyframes'}` : undefined}>
      <Tiles label="Motion" tiles={TILES} value={value} onPick={(kind) => kind !== value && apply(kind, strength, kept)} />
      <Dimmed why={why}>
        <ChipRow
          label="Strength"
          items={STRENGTHS}
          current={STRENGTHS.find((s) => Math.abs(s.id - strength) < 1e-3)?.id ?? null}
          onPick={(s) => motion && s !== motion.strength && apply(motion.kind, s, kept)}
        />
      </Dimmed>
      <Dimmed why={why}>
        <ChipRow
          label="Range"
          items={RANGES}
          current={over}
          disabled={busy}
          onPick={(to) => motion && (to !== over || to === 'sentence') && apply(motion.kind, motion.strength, to)}
        />
      </Dimmed>
    </ToolPanel>
  );
}
