import { openTimelineOf } from '../../../../src/lib/timelineViews';
import { useMemo } from 'react';
import { create } from 'zustand';

import {
  coverDraft,
  duplicateText,
  firstFormat,
  frameAt,
  goodFrames,
  lastCoverFrame,
  newText,
  otherFormat,
  overlayPlace,
  thumbnailOf,
} from '../../../../src/lib/coverParts';
import type { CoverPick, Thumbnail, ThumbnailFormat, ThumbnailText, Transform } from '../../../../src/lib/types';
import { message, runJob, sessionEpoch, useEngine } from '../../engine';
import { allowVision, useModels } from '../../models';
import { onCellular } from '../../settings';
import type { Project, Snapshot, VisionModels } from '../../types';
import { fail } from '../controls';
import { newAssets, type Asset } from '../panels/Media';
import { AI_EDITING, editNext, sayWithUndo } from '../styles';

/** A part of a cover: a text by its index, an image on it, or the picture itself. */
export type Part = number | 'frame' | `image:${number}`;

export const imagePart = (index: number): Part => `image:${index}`;
export const imageIndex = (part: Part | null) => (typeof part === 'string' && part.startsWith('image:') ? Number(part.slice(6)) : null);

/** A cover with one thing changed, or null to change nothing. */
type Build = (cover: Thumbnail, project: Project) => Thumbnail | null;

/** What the panel under the cover works on. */
export type Tool = 'frame' | 'text' | 'image' | 'behind';

type CoverState = {
  format: ThumbnailFormat;
  tool: Tool;
  /** The picture itself is selected while its place is changed. */
  selected: Part | null;
  /** The frame a cover not made yet takes. */
  startUs: number;
  /** What a finger or a slider makes of the cover now, before its edit. */
  moving: Build | null;
  /** The field of the selected text should take the keyboard. */
  typing: boolean;
  /** The user turned something on that needs the person cut out, so its models may be downloaded. */
  person: boolean;
  /** Pick for me kept the frame chosen while it ran, for this format. */
  kept: ThumbnailFormat | null;
};

export const useCover = create<CoverState>(() => ({
  format: 'cover_9x16',
  tool: 'frame',
  selected: null,
  startUs: 0,
  moving: null,
  typing: false,
  person: false,
  kept: null,
}));

const set = useCover.setState;

/** Starts the cover editor on the project's cover, or on one it would make at the playhead. */
export function openCover() {
  const { snapshot, transport } = useEngine.getState();
  set({
    format: firstFormat(snapshot?.project),
    tool: 'frame',
    selected: null,
    startUs: transport.tUs,
    moving: null,
    typing: false,
    person: false,
    kept: null,
  });
}

export const showFormat = (format: ThumbnailFormat) => set({ format, selected: null, moving: null });

/** Selects a part of the cover, whose tool then opens; null lets go of it. */
export const choose = (part: Part | null) =>
  set(
    part === null ? { selected: null } : { selected: part, tool: part === 'frame' ? 'frame' : typeof part === 'number' ? 'text' : 'image' },
  );

/** Opens a tool on the part of its kind that is selected, else on the topmost one. */
export function openTool(tool: Tool, cover: Thumbnail) {
  const { selected } = useCover.getState();
  const [texts, images] = [cover.texts.length, cover.overlays?.length ?? 0];
  if (tool === 'text') choose(typeof selected === 'number' ? selected : texts > 0 ? texts - 1 : null);
  else if (tool === 'image') choose(imageIndex(selected) !== null ? selected : images > 0 ? imagePart(images - 1) : null);
  else set({ selected: null });
  set({ tool });
}

/** The cover the editor offers before there is one, from the other format's frame when that has a cover. */
function offered(project: Project, format: ThumbnailFormat, startUs: number, canCutOut: boolean) {
  const timeUs = thumbnailOf(project, otherFormat(format))?.timeUs ?? startUs;
  return coverDraft(format, project, frameAt(project, timeUs), canCutOut);
}

const canCutOut = ({ vision }: { vision: VisionModels | null }) => vision?.mask.missing === 0;

/** The project's cover of `format`, or the one the editor offers. */
export const coverOf = (project: Project, format: ThumbnailFormat) =>
  thumbnailOf(project, format) ?? offered(project, format, useCover.getState().startUs, canCutOut(useModels.getState()));

/** The cover on screen: the project's or the one offered, as a finger has it now; `made` once it is in the project. */
export function useShownCover(project: Project) {
  const format = useCover((s) => s.format);
  const startUs = useCover((s) => s.startUs);
  const moving = useCover((s) => s.moving);
  const cutsOut = useModels(canCutOut);
  const made = thumbnailOf(project, format);
  const still = useMemo(() => made ?? offered(project, format, startUs, cutsOut), [made, project, format, startUs, cutsOut]);
  return { cover: useMemo(() => moving?.(still, project) ?? still, [moving, still, project]), made: !!made };
}

/** Shows the cover as `build` makes it without changing the project; `editCover` follows once the control is let go. */
export function showCover(build: Build) {
  if (!useEngine.getState().snapshot?.openRunLabel) set({ moving: build });
}

/**
 * Changes the cover on screen as one undo step, or into the step before when it had the same `key`; one the editor only
 * offers is made by it. Resolves to the project after it, or null when nothing changed.
 */
export async function editCover(build: Build, key?: string, format = useCover.getState().format): Promise<Snapshot | null> {
  const { moving } = useCover.getState();
  try {
    return await editNext(
      (project) => {
        const next = build(coverOf(project, format), project);
        return next ? [{ type: 'setThumbnail', thumbnail: next }] : [];
      },
      key && `cover:${format}:${key}`,
    );
  } catch (e) {
    fail(e);
    return null;
  } finally {
    set((s) => (s.moving === moving ? { moving: null } : {}));
  }
}

/** A control's two halves for `build`: shown while the value moves, kept when it is let go. */
export const changing = <T>(build: (value: T) => Build) => ({
  onMove: (value: T) => showCover(build(value)),
  onChange: (value: T, key?: string) => void editCover(build(value), key),
});

export const placedPart =
  (part: Part, patch: Partial<Transform>): Build =>
  (cover) => {
    if (part === 'frame') return { ...cover, frame: { ...cover.frame, ...patch } };
    if (typeof part === 'number') return withText(part, (t) => ({ ...t, transform: { ...t.transform, ...patch } }))(cover);
    const index = imageIndex(part)!;
    const overlays = cover.overlays ?? [];
    if (!overlays[index]) return null;
    return { ...cover, overlays: overlays.map((o, i) => (i === index ? { ...o, transform: { ...o.transform, ...patch } } : o)) };
  };

export const transformOfPart = (cover: Thumbnail, part: Part): Transform | null => {
  if (part === 'frame') return cover.frame;
  if (typeof part === 'number') return cover.texts[part]?.transform ?? null;
  return cover.overlays?.[imageIndex(part)!]?.transform ?? null;
};

/** The cover with text `index` changed; null once that text is gone. */
export const withText =
  (index: number, change: (text: ThumbnailText) => ThumbnailText) =>
  (cover: Thumbnail): Thumbnail | null =>
    cover.texts[index] ? { ...cover, texts: cover.texts.map((t, i) => (i === index ? change(t) : t)) } : null;

/** Takes the frame at `timeUs`, also instead of the image the cover was made from. */
export const framed =
  (timeUs: number): Build =>
  (cover, project) => {
    const at = frameAt(project, timeUs);
    return cover.timeUs === at && !cover.image ? null : { ...cover, image: null, timeUs: at };
  };

/** How many texts the cover of `format` has after an edit, 0 when it changed nothing or another cover shows now. */
const textsIn = (after: Snapshot | null, format: ThumbnailFormat) =>
  after?.sessionEpoch === sessionEpoch() && useCover.getState().format === format
    ? (thumbnailOf(after?.project, format)?.texts.length ?? 0)
    : 0;

/** Adds a text ready to type over, in front of the person, and selects it. */
export async function addText() {
  const { format } = useCover.getState();
  const after = await editCover((cover, project) => ({ ...cover, texts: [...cover.texts, newText(cover, project)] }));
  const count = textsIn(after, format);
  if (count === 0) return;
  choose(count - 1);
  set({ typing: true });
}

/** Adds text `index` once more, a little lower, and selects the copy. */
export async function copyText(index: number) {
  const { format } = useCover.getState();
  const count = textsIn(await editCover((cover) => duplicateText(cover, index)), format);
  if (count > 0) choose(count - 1);
}

/** Takes a text or an image off the cover; an image stays in the project. */
export async function removePart(part: Part) {
  const image = imageIndex(part);
  const after = await editCover((cover) =>
    image === null
      ? { ...cover, texts: cover.texts.filter((_, i) => i !== part) }
      : { ...cover, overlays: cover.overlays?.filter((_, i) => i !== image) },
  );
  if (!after) return;
  set({ selected: null });
  sayWithUndo(image === null ? 'Text removed from the cover' : 'Image removed from the cover', after);
}

/** Puts an image on the cover of `format` in its corner and selects it; one the project does not have yet joins it in the
 * same step. */
export async function addImage(asset: Asset, format = useCover.getState().format) {
  const epoch = sessionEpoch();
  try {
    const after = await editNext((project) => {
      const cover = coverOf(project, format);
      const overlays = [...(cover.overlays ?? []), { assetId: asset.id, transform: overlayPlace(format, asset) }];
      return [...newAssets(project, [asset]), { type: 'setThumbnail', thumbnail: { ...cover, overlays } }];
    });
    const count = thumbnailOf(after?.project, format)?.overlays?.length ?? 0;
    if (count > 0 && epoch === sessionEpoch() && useCover.getState().format === format) choose(imagePart(count - 1));
  } catch (e) {
    fail(e);
  }
}

/** Removes the cover on screen from the project. */
export async function removeCover() {
  const { format } = useCover.getState();
  try {
    const after = await editNext((project) => (thumbnailOf(project, format) ? [{ type: 'removeThumbnail', format }] : []));
    if (!after) return;
    set({ selected: null, moving: null });
    sayWithUndo(format === 'cover_9x16' ? 'Cover removed' : 'YouTube thumbnail removed', after);
  } catch (e) {
    fail(e);
  }
}

/** Makes the cover the editor offers, for what needs one in the project, such as its export. */
export async function makeOffered(format: ThumbnailFormat) {
  await editNext((project) => (thumbnailOf(project, format) ? [] : [{ type: 'setThumbnail', thumbnail: coverOf(project, format) }]));
}

/** Turns on something that needs the person cut out, asking first when its models would download over mobile data. */
export async function withPerson(change: () => void) {
  const { format } = useCover.getState();
  const epoch = sessionEpoch();
  try {
    if (!(await allowVision('mask', await onCellular()))) return;
    if (epoch !== sessionEpoch() || useCover.getState().format !== format) return;
    set({ person: true });
    change();
  } catch (e) {
    fail(e);
  }
}

type Picks = { epoch: string | undefined; on: string | undefined; candidates: CoverPick['candidates'] };

/** The frames Pick for me found last, for either format, in the project they were found in. */
const usePicked = create<{ picks: Picks | null }>(() => ({ picks: null }));

/** The found frames worth showing that the video still has, best first. */
export function usePicks(project: Project) {
  const epoch = useEngine((s) => s.snapshot?.sessionEpoch);
  const on = useEngine((s) => openTimelineOf(s.snapshot)?.id);
  const picks = usePicked((s) => s.picks);
  return useMemo(() => {
    const last = lastCoverFrame(project);
    return picks && picks.epoch === epoch && picks.on === on ? goodFrames(picks.candidates).filter((c) => c.timeUs <= last) : [];
  }, [picks, epoch, on, project]);
}

/** Finds the frames that suit the cover on screen best and takes the best one, unless another frame was chosen meanwhile. */
export async function pickFrames() {
  const { format } = useCover.getState();
  const epoch = sessionEpoch();
  const timelineNow = () => openTimelineOf(useEngine.getState().snapshot);
  const on = timelineNow();
  const frameNow = () => {
    const cover = thumbnailOf(useEngine.getState().snapshot?.project, format);
    return cover ? (cover.image ?? cover.timeUs) : null;
  };
  const before = frameNow();
  try {
    if (!(await allowVision('frames', await onCellular())) || epoch !== sessionEpoch()) return;
    set({ kept: null });
    const job = await runJob('coverPick', { format, epoch });
    if (epoch !== sessionEpoch() || job.cancelled) return;
    if (job.error) return void useEngine.setState({ error: message(job.error) });
    const { candidates }: CoverPick = job.result;
    usePicked.setState({ picks: { epoch, on: on?.id, candidates } });
    const [best] = candidates;
    if (!best) return;
    // Another timeline is open by now: the frames are not of its video, and wait on theirs.
    if (timelineNow()?.id !== on?.id) return void useEngine.setState({ info: `Frames for the cover of “${on?.name}” are ready. Open it to choose one.` });
    if (frameNow() !== before) return set({ kept: format });
    if (useEngine.getState().snapshot?.openRunLabel) return void useEngine.setState({ error: AI_EDITING });
    await editNext((project) => {
      const next = framed(best.timeUs)(coverOf(project, format), project);
      return next ? [{ type: 'setThumbnail', thumbnail: next }] : [];
    });
  } catch (e) {
    fail(e);
  }
}
