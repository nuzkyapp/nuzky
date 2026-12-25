import type { SafeArea } from "../../lib/types";

/** The parts of the frame Reels and TikTok cover with their interface, dimmed, around the free area. */
export function SafeZone({ area, width, height }: { area: SafeArea; width: number; height: number }) {
  const pct = (v: number, of: number) => `${(v / of) * 100}%`;
  const band = "pointer-events-none absolute bg-black/45";
  return (
    <>
      <div className={`${band} inset-x-0 top-0`} style={{ height: pct(area.top, height) }} />
      <div className={`${band} inset-x-0 bottom-0`} style={{ height: pct(height - area.bottom, height) }} />
      <div className={`${band} left-0`} style={{ top: pct(area.top, height), bottom: pct(height - area.bottom, height), width: pct(area.left, width) }} />
      <div className={`${band} right-0`} style={{ top: pct(area.top, height), bottom: pct(height - area.bottom, height), width: pct(width - area.right, width) }} />
      <div
        className="pointer-events-none absolute border border-dashed border-fg/50"
        style={{ left: pct(area.left, width), top: pct(area.top, height), width: pct(area.right - area.left, width), height: pct(area.bottom - area.top, height) }}
      />
    </>
  );
}
