import { ChevronsLeftRight } from "lucide-react";
import { CUTS, EDGES, type Layout } from "./layout";
import { Joint } from "./Take";
import { Big } from "./parts";

/** All six pieces side by side again, with what the person just did written on the snow. */
export function DoneStep({ l, open, look }: { l: Layout; open: () => void; look: () => void }) {
  const { x, y, z } = l;
  const text = { fontSize: 24 * z, letterSpacing: -0.7 * z, top: y + 724 * z };
  return (
    <>
      <div aria-hidden className="pointer-events-none absolute inset-x-0 top-0" style={{ height: l.stage }}>
        {CUTS.map((c) => (
          <div key={c} data-snap={c}>
            <Joint x={x + l.edges[c + 1]} height={l.stage} radius={10} />
            <span className="wel-marker absolute flex size-[22px] items-center justify-center rounded-[7px] text-fg" style={{ left: x + l.edges[c + 1] - 11, top: y + 617 * z - 11 }}>
              <ChevronsLeftRight size={13} />
            </span>
          </div>
        ))}
      </div>
      <h1 id="welcome-question" className="wel-ink absolute font-bold whitespace-nowrap">
        <span data-last className="absolute -translate-y-1/2" style={{ ...text, left: x + (EDGES[1] + 20) * z }}>
          Five cuts.
        </span>{" "}
        <span data-last className="absolute -translate-y-1/2" style={{ ...text, left: x + (EDGES[2] + 20) * z }}>
          That was editing.
        </span>
      </h1>
      <div data-last className="absolute -translate-y-1/2" style={{ left: x + (EDGES[3] + 20) * z, top: y + 724 * z }}>
        <button type="button" data-look onClick={look} className="wel-navy h-11 rounded-full px-[18px] text-[15px] font-semibold whitespace-nowrap text-white">
          Look around first
        </button>
      </div>
      <div data-last className="absolute -translate-y-1/2" style={{ left: x + (EDGES[4] + 18) * z, top: y + 724 * z }}>
        <Big variant="primary" data-continue data-open-video onClick={open}>
          Open a video
        </Big>
      </div>
    </>
  );
}
