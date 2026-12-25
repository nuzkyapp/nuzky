import { useEffect, useRef, type ReactNode } from "react";
import { Loader2 } from "lucide-react";
import { api } from "../../lib/api";
import { startPicking } from "../../lib/follow";
import { NO_ROOM, clipToFollow, roomToFollow } from "../../lib/framing";
import { useReframe } from "../../lib/reframe";
import { findClip, transformAtPlayhead, undoAction, useEditor } from "../../lib/store";
import type { Snapshot } from "../../lib/types";
import { Button } from "../ui";

export const CHIP =
  "absolute bottom-2 left-1/2 z-20 flex h-7 max-w-[calc(100%-16px)] -translate-x-1/2 items-center gap-1.5 whitespace-nowrap rounded-lg bg-black/70 pl-2 pr-1 text-[12px] text-fg";

/** A small capsule of the status chip. */
export function ChipButton({ children, ...rest }: { onClick: () => void; children: ReactNode; title?: string; variant?: "primary"; disabled?: boolean; disabledReason?: string }) {
  return (
    <Button pill className="h-5 shrink-0 px-2 text-[11px]" {...rest}>
      {children}
    </Button>
  );
}

/**
 * Bottom middle of the preview area, above the transport, in the cover's status chip: a job's progress with Stop,
 * then what it did with Undo while it is still the newest step, and Done. The chip goes away under the keyboard's
 * focus; `back` names the control that started the job, which gets the focus instead.
 */
export function JobChip({
  id,
  working,
  done,
  close,
  back,
  action,
  place = "bottom-2",
}: {
  id: string | null;
  working: string;
  done: { snap: Snapshot; text: string } | null;
  close: () => void;
  back: string;
  /** What to do next with the result, before Undo. */
  action?: ReactNode;
  /** Higher while another chip shows under it. */
  place?: string;
}) {
  const chip = CHIP.replace("bottom-2", place);
  const job = useEditor((s) => (id ? s.jobs[id] : undefined));
  // Undo applies only while the job's step is the newest; any later edit hides it.
  useEditor((s) => s.snap);
  const ref = useRef<HTMLDivElement>(null);
  const leave = () => {
    if (ref.current?.contains(document.activeElement)) document.querySelector<HTMLElement>(back)?.focus();
  };
  if (id)
    return (
      <div ref={ref} className={chip} role="status">
        <Loader2 size={13} className="shrink-0 animate-spin text-accent" />
        <span className="tabular truncate">
          {job?.phase ?? working}
          {job && job.progress > 0 ? ` · ${Math.round(job.progress * 100)}%` : "…"}
        </span>
        <ChipButton
          onClick={() => {
            leave();
            void api.cancelJob(id);
          }}
        >
          Stop
        </ChipButton>
      </div>
    );
  if (!done) return null;
  const undo = undoAction(done.snap);
  if (!undo.valid?.()) return null;
  const finish = () => {
    leave();
    close();
  };
  return (
    <div ref={ref} className={chip} role="status">
      <span className="truncate" title={done.text}>
        {done.text}
      </span>
      {action}
      <ChipButton
        onClick={() => {
          finish();
          undo.run();
        }}
      >
        Undo
      </ChipButton>
      <ChipButton onClick={finish}>Done</ChipButton>
    </div>
  );
}

/**
 * The reframe's chip; closing it by keyboard returns focus to Ratio, where Reframe was chosen. After Fill it offers
 * Follow for the video at the playhead, for when the face it followed is not the one to keep in the frame.
 */
export function ReframeStatus() {
  const id = useReframe((s) => s.job);
  const done = useReframe((s) => s.done);
  const clipId = useEditor((s) => (done?.follow && s.snap ? clipToFollow(s.snap.project, s.timeUs) : null));
  const room = useEditor((s) => {
    const clip = clipId && s.snap ? findClip(s.snap.project, clipId)?.clip : undefined;
    const assetId = clip?.content.type === "media" ? clip.content.assetId : null;
    const asset = s.snap?.project.assets.find((a) => a.id === assetId);
    return !!clip && !!asset && roomToFollow(asset, s.snap!.project.canvas, transformAtPlayhead(clip, s.timeUs));
  });
  const why = !clipId ? "Move the playhead over a video clip" : !room ? NO_ROOM : undefined;
  const action = done?.follow && (
    <ChipButton
      disabled={!!why}
      disabledReason={why}
      title="Box a person or a thing in the preview, and the picture keeps it in the frame through the clip"
      onClick={() => {
        if (!clipId) return;
        useEditor.getState().select([clipId]);
        startPicking(clipId);
      }}
    >
      Choose what to follow
    </ChipButton>
  );
  return <JobChip id={id} working="Following the face" done={done} close={() => useReframe.setState({ done: null })} back="[data-ratio]" action={action} />;
}

/** The clip a mode of choosing in the preview is about and whether the playhead is over it. `stop` ends the mode once the clip is not selected, alone unless `among` others, the video plays or an agent edits. */
export function useChoosing(clipId: string | null, stop: () => void, among = false) {
  const clip = useEditor((s) => (clipId && s.snap ? findClip(s.snap.project, clipId)?.clip : undefined));
  const selected = useEditor((s) => !!clipId && s.selection.includes(clipId) && (among || s.selection.length === 1));
  const over = useEditor((s) => !!clip && s.timeUs >= clip.startUs && s.timeUs < clip.startUs + clip.durationUs);
  const stopped = useEditor((s) => s.playing || !!s.aiRun);
  useEffect(() => {
    if (clipId && (!selected || stopped)) stop();
  }, [clipId, selected, stopped, stop]);
  return { clip, over };
}
