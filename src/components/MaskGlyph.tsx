import { PenTool } from "lucide-react";
import { maskCorners } from "../lib/maskShape";
import type { MaskKind } from "../lib/types";

/** A mask's shape as a small drawing, what it shows filled. */
export function MaskGlyph({ kind, size }: { kind: MaskKind; size: number }) {
  if (kind === "path") return <PenTool size={size} strokeWidth={1.6} aria-hidden className="shrink-0" />;
  const corners = maskCorners({ kind });
  const shape = { fill: "currentColor", fillOpacity: 0.25, stroke: "currentColor", strokeWidth: 1.5, strokeLinejoin: "round" as const };
  return (
    <svg width={size} height={size} viewBox="0 0 20 20" aria-hidden className="shrink-0">
      {kind === "circle" && <circle cx={10} cy={10} r={7.5} {...shape} />}
      {kind === "rectangle" && <rect x={2.5} y={4} width={15} height={12} rx={1} {...shape} />}
      {kind === "linear" && (
        <>
          <rect x={2.5} y={2.5} width={15} height={7.5} fill="currentColor" fillOpacity={0.25} />
          <path d="M1.5 10h17" stroke="currentColor" strokeWidth={1.5} strokeLinecap="round" />
        </>
      )}
      {kind === "mirror" && (
        <>
          <rect x={2.5} y={6} width={15} height={8} fill="currentColor" fillOpacity={0.25} />
          <path d="M1.5 6h17M1.5 14h17" stroke="currentColor" strokeWidth={1.5} strokeLinecap="round" />
        </>
      )}
      {corners && <polygon points={corners.map(([x, y]) => `${2.5 + x * 15},${3 + y * 14}`).join(" ")} {...shape} />}
    </svg>
  );
}
