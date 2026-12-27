import { MousePointerClick } from "lucide-react";
import { useClicks, zoomOnClicks } from "../../lib/clicks";
import type { Asset, Clip } from "../../lib/types";
import { Button } from "../ui";

/**
 * Zoom on clicks, in Transform of a clip of a screen recording made in Nuzky: zooms in where the user clicked while
 * recording, as keyframes that edit like any others. A clip placed on the timeline gets it at once; this does it again.
 */
export function ZoomOnClicksButton({ clip, asset }: { clip: Clip; asset: Asset }) {
  const clicks = useClicks((s) => s.byAsset[asset.id] ?? 0);
  if (clicks === 0 || clip.content.type !== "media") return null;
  const t = clip.content.transform;
  const why =
    ((t.rotation % 360) + 360) % 360 !== 0 || t.scale < 0.999 || clip.content.flipHorizontal || clip.content.flipVertical
      ? "Set the picture upright, unflip it and fit or fill the frame first"
      : undefined;
  return (
    <Button
      data-zoom-clicks
      className="w-full justify-center gap-1.5"
      disabled={!!why}
      disabledReason={why}
      title={`Zoom in where you clicked while recording${clip.keyframes.length > 0 ? ", replacing the clip's keyframes" : ""}`}
      onClick={() => void zoomOnClicks(clip.id)}
    >
      <MousePointerClick size={14} />
      Zoom on clicks
    </Button>
  );
}
