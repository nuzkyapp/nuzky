import { byPart, partsOf, placeIn, savedLayouts, type LayoutPart } from "../../lib/savedLayouts";
import { useEditor } from "../../lib/store";
import type { Clip } from "../../lib/types";
import { OwnTiles } from "./OwnTiles";

/** A saved layout's parts drawn in the frame's shape, numbered in the order clips fill them, part 1 on top. */
function LayoutDiagram({ parts, aspect }: { parts: LayoutPart[]; aspect: number }) {
  const [w, h] = aspect >= 4 / 3 ? [80, 80 / aspect] : [44 * aspect, 44];
  return (
    <svg aria-hidden className="absolute inset-0 m-auto max-w-[calc(100%-8px)]" width={w} height={h} viewBox={`0 0 ${w} ${h}`}>
      <rect x={0.5} y={0.5} width={w - 1} height={h - 1} rx={2} className="fill-none stroke-white/[.14]" />
      {parts
        .map((part, i) => ({ part, i }))
        .reverse()
        .map(({ part: { rect: [l, t, r, b], shape }, i }) => {
          const [pw, ph] = [Math.max(2, (r - l) * w - 2), Math.max(2, (b - t) * h - 2)];
          const rx = Math.max(2, (shape.radius * Math.min(pw, ph)) / 2);
          return (
            <g key={i}>
              <rect x={l * w + 1} y={t * h + 1} width={pw} height={ph} rx={rx} className="fill-bg" />
              <rect x={l * w + 1} y={t * h + 1} width={pw} height={ph} rx={rx} strokeWidth={1.5} className="fill-white/[.14] stroke-bg" />
              <text x={((l + r) / 2) * w} y={((t + b) / 2) * h} dominantBaseline="central" textAnchor="middle" className="fill-fg/80 text-[10px] font-semibold">
                {i + 1}
              </text>
            </g>
          );
        })}
    </svg>
  );
}

/**
 * The user's own layouts for as many clips as are selected: + saves the selected clips' places and edges under a name,
 * a tile puts the clips in them, the clip on the highest track in part 1.
 */
export function MyLayouts({ ordered }: { ordered: Clip[] }) {
  const project = useEditor((s) => s.snap!.project);
  const aspect = project.canvas.width / project.canvas.height;
  const save = (name: string) => {
    const parts = partsOf(project, ordered, useEditor.getState().timeUs);
    return parts ? savedLayouts.save({ name, parts }) : "Bring every selected clip into the frame to save their layout.";
  };
  return (
    <OwnTiles
      list={savedLayouts}
      title="My layouts"
      add="Save the layout of the selected clips"
      shown={(l) => l.parts.length === ordered.length}
      selected={(l) => !!byPart(project, ordered, l.parts)}
      onPick={(l) => placeIn(ordered.map((c) => c.id), l.parts)}
      onSave={save}
      draw={(l) => <LayoutDiagram parts={l.parts} aspect={aspect} />}
    />
  );
}
