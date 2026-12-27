import { create } from "zustand";
import { stopPickingScreen, useKey } from "./chromaKey";
import { cropEdits, dragCrop, ratioCrop, recordedCrop, ratioOf, resizeCrop, sameCrop, seenCrop, shareRatio, turnsOf, type CropGrip, type CropRatio } from "./crop";
import { flipsOf } from "./flip";
import { stopPicking, useFollow } from "./follow";
import type { Pt } from "./hit";
import { stopDrawing, useMaskUi } from "./maskUi";
import { stopMarking, useObject } from "./object";
import { usePreview } from "./preview";
import { NO_CROP } from "./presets";
import { useReframe } from "./reframe";
import { closeSource } from "./source";
import { aiLocked, editClip, findClip, transformAtPlayhead, useEditor, whenPaused } from "./store";
import { sameTimeline } from "./timelineViews";
import type { Asset, Clip, Crop } from "./types";

interface Shaped {
  /** Of the picture as recorded, as the project keeps it, so a flip meanwhile leaves it on the same part. */
  crop: Crop;
  ratio: CropRatio;
}

interface Cropping extends Shaped {
  clipId: string;
  /** Quarter turns clockwise the picture shows at. */
  turns: number;
  /** The crop the clip had when this one opened. */
  start: Crop;
  /** The playhead when the crop opened or last changed, where a crop that changes between keyframes is written. */
  timeUs: number;
  /** What each drag and choice of a ratio started from, the last one at the end. */
  past: Shaped[];
}

/** The crop chosen in the preview, which reaches the project once it is done. */
export const useCropping = create<{ at: Cropping | null }>(() => ({ at: null }));

useEditor.subscribe((s, prev) => {
  if (prev.snap && s.snap !== prev.snap && !sameTimeline(s.snap, prev.snap)) cancelCrop();
});
// An export has the crop that shows, not the one before it.
useEditor.subscribe((s, prev) => void (s.exportOpen && !prev.exportOpen && finishCrop()));
// The preview shows one thing to choose at a time.
useFollow.subscribe((s) => void (s.picking && finishCrop()));
useKey.subscribe((s) => void (s.picking && finishCrop()));
useObject.subscribe((s) => void (s.marking && finishCrop()));
useMaskUi.subscribe((s) => void (s.drawing && finishCrop()));

/** The video or picture clip `id` and its file, which the preview can crop. */
export function croppable(id: string | undefined): { clip: Clip; asset: Asset } | null {
  const project = useEditor.getState().snap?.project;
  const clip = project && id ? findClip(project, id)?.clip : undefined;
  const content = clip?.content;
  const asset = content?.type === "media" ? project!.assets.find((a) => a.id === content.assetId) : undefined;
  return clip && asset && asset.kind !== "audio" && asset.width > 0 && asset.height > 0 ? { clip, asset } : null;
}

/** Opens the crop over the clip at the playhead, or at its start. A playing video pauses first. */
export function startCrop(clipId: string) {
  if (useCropping.getState().at?.clipId === clipId || !croppable(clipId) || aiLocked()) return;
  whenPaused(() => {
    const found = croppable(clipId);
    if (!found) return;
    const { clip, asset } = found;
    const { timeUs, seek, select } = useEditor.getState();
    const over = timeUs >= clip.startUs && timeUs < clip.startUs + clip.durationUs;
    if (!over) seek(clip.startUs);
    select([clipId]);
    closeSource();
    stopPicking();
    stopPickingScreen();
    stopMarking();
    stopDrawing();
    useFollow.setState({ done: null });
    useReframe.setState({ done: null });
    usePreview.setState({ compare: null });
    const at = over ? timeUs : clip.startUs;
    const transform = transformAtPlayhead(clip, at);
    const [crop, turns] = [transform.crop ?? NO_CROP, turnsOf(transform.rotation)];
    useCropping.setState({ at: { clipId, turns, crop, start: crop, timeUs: at, ratio: ratioOf(seenCrop(crop, flipsOf(clip), turns), asset, turns), past: [] } });
  });
}

/** Changes the crop as the preview shows it. `step`: Undo comes back to how it was before. */
function change(build: (seen: Crop, share: number | null) => Crop, step: boolean, chosen?: CropRatio) {
  const { at } = useCropping.getState();
  const found = croppable(at?.clipId);
  if (!at || !found) return;
  const flips = flipsOf(found.clip);
  const ratio = chosen ?? at.ratio;
  const crop = recordedCrop(build(seenCrop(at.crop, flips, at.turns), shareRatio(ratio, found.asset, at.turns)), flips, at.turns);
  useCropping.setState({ at: { ...at, crop, ratio, timeUs: useEditor.getState().timeUs, past: step ? [...at.past, { crop: at.crop, ratio: at.ratio }] : at.past } });
}

export const chooseRatio = (ratio: CropRatio) => change((seen, share) => (share === null ? seen : ratioCrop(seen, share)), true, ratio);

/** Drags `grip` by `by`, in shares of the picture, from where the crop was `from`; `hold` keeps its shape without a ratio too. */
export const dragCropTo = (from: Crop, grip: CropGrip, by: Pt, snap: Pt, hold: boolean, step: boolean) =>
  change((_, share) => dragCrop(from, grip, by, snap, share ?? (hold ? (1 - from.left - from.right) / (1 - from.top - from.bottom) : null)), step);

export const nudgeCrop = (by: Pt) => change((seen) => dragCrop(seen, [0, 0], by, [0, 0], null), true);
export const growCrop = (factor: number) => change((seen) => resizeCrop(seen, factor), true);

/** A crop typed in the inspector while the preview shows the crop. */
export const typeCrop = (crop: Crop) => useCropping.setState(({ at }) => ({ at: at && { ...at, crop, ratio: "free", timeUs: useEditor.getState().timeUs, past: [...at.past, { crop: at.crop, ratio: at.ratio }] } }));

export const undoCrop = () =>
  useCropping.setState(({ at }) => {
    const last = at?.past.at(-1);
    return { at: at && last ? { ...at, ...last, past: at.past.slice(0, -1) } : at };
  });

export function cancelCrop() {
  if (useCropping.getState().at) useCropping.setState({ at: null });
}

/** Closes the crop and puts it on the clip as one step, or nothing when it is as it was. */
export function finishCrop() {
  const { at } = useCropping.getState();
  if (!at) return;
  useCropping.setState({ at: null });
  if (!croppable(at.clipId) || sameCrop(at.crop, at.start) || aiLocked()) return;
  void editClip(at.clipId, (c, _track, project) => cropEdits(c, project, at.timeUs, at.crop));
}

/** The key's action: crops the one selected video or picture, or puts the open crop on it. */
export function toggleCrop() {
  if (useCropping.getState().at) return finishCrop();
  const { selection } = useEditor.getState();
  if (selection.length === 1) startCrop(selection[0]);
}
