import { useEffect } from "react";
import { Plus, Sparkles } from "lucide-react";
import { fillWithAi } from "../../lib/templates";
import { emptyShots, fillsShot, type EmptyShot } from "../../lib/shots";
import { aiLocked, useEditor } from "../../lib/store";
import { formatDuration } from "../../lib/time";
import type { Project } from "../../lib/types";
import { Button, lockedProps, useLockReason } from "../ui";
import { addDropResolver, pickAndFill } from "./assets";

const NONE: EmptyShot[] = [];
export const useEmptyShots = () => useEditor((s) => (s.snap ? emptyShots(s.snap.project) : NONE));

/** What is dragged now, a file or media of the project; null while nothing with a picture is. */
export function useDraggedPicture() {
  const dragged = useEditor((s) => (s.assetDrag ? s.snap?.project.assets.find((a) => a.id === s.assetDrag!.assetId) : undefined));
  const file = useEditor((s) => (s.fileDrag && s.fileDrag.kind !== "audio" ? s.fileDrag : null));
  if (dragged) return dragged.kind === "audio" ? null : { kind: dragged.kind, durationUs: dragged.kind === "image" ? undefined : dragged.durationUs };
  return file && { kind: file.kind ?? ("video" as const), durationUs: undefined };
}

/** The user's own media, which the AI can fill the shots with. */
const ownMedia = (project: Project) => project.assets.some((a) => a.kind !== "audio" && !a.emptyShot);

/** The shots of a template that wait for footage, at the top of Media: each takes a drop or a click. */
export function EmptyShots() {
  const shots = useEmptyShots();
  const lock = useLockReason();
  const hasMedia = useEditor((s) => !!s.snap && ownMedia(s.snap.project));
  const picture = useDraggedPicture();
  const at = useEditor((s) => s.assetDrag ?? s.fileDrag);

  useEffect(
    () =>
      addDropResolver((x, y, media) => {
        if (media?.kind === "audio" || aiLocked()) return null;
        const id = document.elementFromPoint(x, y)?.closest<HTMLElement>("[data-shot]")?.dataset.shot;
        return id ? { trackId: null, startUs: 0, replaceId: null, fillId: id } : null;
      }),
    [],
  );
  const over = picture && at && !lock ? document.elementFromPoint(at.x, at.y)?.closest<HTMLElement>("[data-shot]")?.dataset.shot : undefined;

  if (shots.length === 0) return null;
  return (
    <section aria-label="Empty shots" className="flex shrink-0 flex-col gap-2 border-b border-white/[.06] px-3.5 pb-3.5">
      <h3 className="tabular text-[13px] font-semibold text-fg [@media(max-height:720px)]:sr-only">{shots.length === 1 ? "1 empty shot" : `${shots.length} empty shots`}</h3>
      <div className="flex min-w-0 gap-2">
        <Button
          onClick={fillWithAi}
          disabled={!hasMedia}
          disabledReason="Import your videos first, then the AI picks the moments."
          title="The AI picks the moments and puts the cuts on the beat"
          className="h-7 min-w-0 flex-1 px-2 text-[12px]"
        >
          <Sparkles size={13} className="shrink-0" /> Fill with AI
        </Button>
        <Button onClick={() => void pickAndFill(shots[0].clip.id, true)} title="They go in the shots in the order you choose them" className="h-7 min-w-0 flex-1 px-2 text-[12px]">
          Choose videos…
        </Button>
      </div>
      <div className="scroll-shown -mr-2 grid max-h-[146px] grid-cols-[repeat(auto-fill,minmax(164px,1fr))] gap-1.5 overflow-y-auto pr-2 [@media(max-height:720px)]:max-h-[70px]">
        {shots.map((shot) => (
          <Shot key={shot.clip.id} shot={shot} lock={lock} hot={over === shot.clip.id} short={over === shot.clip.id && !!picture && !fillsShot(picture, shot)} offered={!!picture && !lock} />
        ))}
      </div>
    </section>
  );
}

function Shot({ shot, lock, hot, short, offered }: { shot: EmptyShot; lock: string | null; hot: boolean; short: boolean; offered: boolean }) {
  const { clip, asset } = shot;
  const here = useEditor((s) => s.timeUs >= clip.startUs && s.timeUs < clip.startUs + clip.durationUs);
  const length = formatDuration(clip.durationUs);
  return (
    <button
      type="button"
      data-shot={clip.id}
      aria-label={`${asset.name}, ${length}, empty. Choose a video or picture`}
      title={`Choose a video or picture for “${asset.name}”, or drop one here`}
      onClick={() => void pickAndFill(clip.id, false)}
      // The preview shows where in the video the shot is.
      onFocus={() => useEditor.getState().seek(clip.startUs)}
      {...lockedProps(lock)}
      className={`flex h-8 min-w-0 items-center gap-2 rounded-lg border px-2.5 text-left text-[12px] transition-colors duration-[120ms] ease-out aria-disabled:cursor-not-allowed aria-disabled:opacity-40 ${
        short ? "border-danger bg-danger/15" : hot ? "border-accent bg-accent/15" : `border-dashed ${offered ? "border-white/45" : "border-white/20"} ${here ? "bg-white/[.08]" : ""} hover:bg-white/[.08]`
      }`}
    >
      <Plus size={13} className={`shrink-0 ${hot && !short ? "text-accent" : "text-muted"}`} />
      <span className="min-w-0 flex-1 truncate text-fg">{asset.name}</span>
      <span className={`tabular shrink-0 ${short ? "text-danger" : "text-muted"}`}>{short ? "Too short" : length}</span>
    </button>
  );
}
