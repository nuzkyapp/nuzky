import { useEffect, useState, type ReactNode } from "react";
import { useShallow } from "zustand/react/shallow";
import { AlertCircle, AlertTriangle, Ellipsis, Palette, Plus } from "lucide-react";
import { COMMON_PROFILES, LOG_GROUPS, LOG_PROFILES, applyLut, loadLuts, lutOf, pickAndImportLut, removeLut, useLuts, type LutInfo } from "../../lib/color";
import { FILTERS, sameAdjust } from "../../lib/presets";
import { addAdjustmentLayer, findClip, useEditor } from "../../lib/store";
import { SAMPLE_CLIP, frameIn, useCanvasRatio, usePausedPlayhead, type TileSource } from "../../lib/tiles";
import type { EditCmd, LogProfile, Lut } from "../../lib/types";
import { BeforeAfter, Button, LockReason, Menu, PictureGrid, PresetTile, TilePicture, lockedProps, useLockReason } from "../ui";
import { ImportTile } from "./assets";

const NO_CLIP = "Select a video, image or adjustment clip first";
const NO_LOG = "An adjustment layer has no camera footage; convert the clip itself";

type Change = Partial<Pick<Extract<EditCmd, { type: "updateClip" }>, "adjust" | "lut" | "log">>;

/** A tile's picture: split as `before` top left and with its look bottom right, or `before` alone. */
function Look({ before, after }: { before: TileSource; after?: TileSource }) {
  const picture = (source: TileSource) => <TilePicture source={source} playing={false} />;
  return after ? <BeforeAfter before={picture(before)} after={picture(after)} /> : picture(before);
}

/**
 * What a tile shows: `clipId` with a change, drawn by the engine as the export draws it, at the playhead when it is on
 * the clip and else at the clip's nearest frame; the sample video with the change while there is no clip to show it on.
 */
function useLooks(clipId: string | null, startUs: number, endUs: number) {
  const epoch = useEditor((s) => s.snap?.sessionEpoch);
  const revision = useEditor((s) => s.snap?.revision);
  const fps = useEditor((s) => s.snap?.project.canvas.fps ?? 30);
  const playhead = usePausedPlayhead();
  const atUs = clipId ? frameIn(playhead, startUs, endUs, fps) : 0;
  return (name: string, change: Change): TileSource => ({
    key: `look ${epoch} ${revision} ${clipId ?? SAMPLE_CLIP} ${atUs} ${name}`,
    scene: () => {
      const cmds: EditCmd[] = [{ type: "updateClip", clipId: clipId ?? SAMPLE_CLIP, ...change }];
      return clipId ? { type: "edits", cmds, atUs, fromUs: atUs, untilUs: atUs } : { type: "sample", cmds, atUs, fromUs: atUs, untilUs: atUs };
    },
  });
}

/** The single selected video, image or adjustment clip, if any, and where it is on the timeline. */
function useFilterTarget() {
  return useEditor(
    useShallow((s) => {
      const none = { clipId: null, startUs: 0, endUs: 0, adjust: null, log: "none" as LogProfile, lut: null as Lut | null, adjustment: false };
      if (!s.snap || s.selection.length !== 1) return none;
      const found = findClip(s.snap.project, s.selection[0]);
      const c = found?.clip.content;
      if (!found || !c) return none;
      const place = { clipId: found.clip.id, startUs: found.clip.startUs, endUs: found.clip.startUs + found.clip.durationUs };
      if (c.type === "adjustment") return { ...place, adjust: c.adjust, log: "none" as LogProfile, lut: c.lut ?? null, adjustment: true };
      const asset = c.type === "media" ? s.snap.project.assets.find((a) => a.id === c.assetId) : undefined;
      if (c.type !== "media" || !asset || asset.kind === "audio") return none;
      return { ...place, adjust: c.adjust, log: c.log ?? "none", lut: c.lut ?? null, adjustment: false };
    }),
  );
}

function Heading({ title, children }: { title: string; children?: ReactNode }) {
  return (
    <div className="flex min-h-6 items-center justify-between gap-2">
      <h3 className="text-[13px] font-semibold text-fg">{title}</h3>
      {children}
    </div>
  );
}

export function FiltersTab() {
  const target = useFilterTarget();
  const { clipId, adjust } = target;
  const edit = useEditor((s) => s.edit);
  const look = useLooks(clipId, target.startUs, target.endUs);
  const before = look("filter none", { adjust: FILTERS[0].adjust });
  return (
    <div className="scroll-shown flex flex-col gap-4 overflow-y-auto p-3.5">
      <ImportTile label="Adjustment layer" onClick={() => void addAdjustmentLayer()} className="w-full" data-add-adjustment title="Add a layer from the playhead whose LUT, filter and adjustments change every clip below it" />
      {!clipId && (
        <p className="flex items-center gap-1.5 text-[12px] text-muted">
          <Palette size={14} className="shrink-0" /> Select one video, image or adjustment clip to add a LUT or filter.
        </p>
      )}
      <section className="flex flex-col gap-2" aria-label="Filters">
        <Heading title="Filters" />
        <PictureGrid dense>
          {FILTERS.map((f) => (
            <PresetTile
              key={f.id}
              label={f.label}
              selected={!!adjust && sameAdjust(adjust, f.adjust)}
              disabled={!clipId}
              title={clipId ? `Apply ${f.label}` : NO_CLIP}
              onClick={() => clipId && edit({ type: "updateClip", clipId, adjust: f.adjust })}
              canvas
            >
              <Look before={before} after={f.id === "none" ? undefined : look(`filter ${f.id}`, { adjust: f.adjust })} />
            </PresetTile>
          ))}
        </PictureGrid>
        {clipId && adjust && !FILTERS.some((f) => sameAdjust(adjust, f.adjust)) && <p className="text-[12px] text-muted">This clip uses custom adjustments. Picking a filter replaces them.</p>}
      </section>
      <Luts target={target} look={look} />
      <LogFootage target={target} look={look} />
    </div>
  );
}

type Target = ReturnType<typeof useFilterTarget>;
type Looks = ReturnType<typeof useLooks>;

/** Camera log profiles: each tile splits the clip's picture as recorded and converted, and one click converts it. */
function LogFootage({ target, look }: { target: Target; look: Looks }) {
  const { clipId, log, adjustment } = target;
  const edit = useEditor((s) => s.edit);
  const [all, setAll] = useState(false);
  const why = !clipId ? NO_CLIP : adjustment ? NO_LOG : null;
  const shown = all ? LOG_PROFILES : LOG_PROFILES.filter((p) => COMMON_PROFILES.includes(p.id) || p.id === log);
  // An adjustment layer has no log profile to convert, so its tiles show the sample video converted.
  const sample = useLooks(null, 0, 0);
  const converted = adjustment ? sample : look;
  const before = converted("log none", { log: "none" });
  const tile = (p: (typeof LOG_PROFILES)[number]) => {
    const selected = log === p.id;
    return (
      <PresetTile
        key={p.id}
        label={p.label}
        selected={selected}
        disabled={!!why}
        title={why ?? (selected ? `Show ${p.name} as recorded` : `Convert from ${p.name}${p.recordedOn ? `, ${p.recordedOn}` : ""}`)}
        onClick={() => clipId && !why && edit({ type: "updateClip", clipId, log: selected ? "none" : p.id })}
        canvas
      >
        <Look before={before} after={converted(`log ${p.id}`, { log: p.id })} />
      </PresetTile>
    );
  };
  return (
    <section className="flex flex-col gap-2" aria-label="Log footage">
      <Heading title="Log footage">
        {/* It only changes what the list shows, so it stays open while an agent edits. */}
        <LockReason.Provider value={null}>
          <Button variant="ghost" className="-mr-1 h-6 px-1 text-[12px] text-accent! hover:text-accent!" aria-expanded={all} onClick={() => setAll(!all)}>
            {all ? "Show fewer" : `Show all ${LOG_PROFILES.length}`}
          </Button>
        </LockReason.Provider>
      </Heading>
      {all ? (
        <div className="flex flex-col gap-4">
          {LOG_GROUPS.map((g) => (
            <div key={g.name} className="flex flex-col gap-1.5">
              <span className="text-[12px] text-muted">{g.name}</span>
              <PictureGrid dense>{g.profiles.map(tile)}</PictureGrid>
            </div>
          ))}
        </div>
      ) : (
        <PictureGrid dense>{shown.map(tile)}</PictureGrid>
      )}
    </section>
  );
}

/** The user's LUTs, over the colour the clip's log profile gives; Import copies .cube files into the library. */
function Luts({ target, look }: { target: Target; look: Looks }) {
  const { clipId, lut } = target;
  const { list, error } = useLuts();
  const lock = useLockReason();
  const edit = useEditor((s) => s.edit);
  const ratio = useCanvasRatio();
  const [menu, setMenu] = useState<{ lut: LutInfo; at: { x: number; y: number }; keyboard: boolean } | null>(null);
  useEffect(() => {
    if (list === null) void loadLuts();
  }, [list]);
  const luts = list ?? [];
  const current = lutOf(lut ?? undefined);
  // The strength the clip's LUT has, which another LUT keeps when it replaces it.
  const strength = current?.strength ?? 1;
  const before = look("lut none", { lut: { type: "none" } });
  const elsewhere = current && list !== null && !luts.some((l) => l.id === current.id);
  const openMenu = (l: LutInfo, at: { x: number; y: number }, keyboard: boolean) => !lock && setMenu({ lut: l, at, keyboard });
  return (
    <section className="flex flex-col gap-2" aria-label="LUTs">
      <Heading title="LUTs">
        <Button variant="ghost" className="-mr-1 h-6 gap-1 px-1 text-[12px] text-accent! hover:text-accent!" data-import-lut onClick={() => void pickAndImportLut()}>
          <Plus size={13} /> Import
        </Button>
      </Heading>
      {error && (
        <p role="alert" className="flex items-start gap-1.5 text-[12px] text-fg">
          <AlertCircle size={14} className="mt-px shrink-0 text-danger" />
          <span>{error}</span>
        </p>
      )}
      {elsewhere && (
        <p role="status" className="flex items-start gap-1.5 text-[12px] text-muted">
          <AlertTriangle size={14} className="mt-px shrink-0 text-warn" />
          <span>{`This clip's ${current.name} LUT isn't on this computer.`}</span>
        </p>
      )}
      <PictureGrid dense>
        {luts.map((l) => {
          const selected = current?.id === l.id;
          return (
            <div key={l.id} className="group relative min-w-0" data-lut={l.name}>
              <div
                className="grid"
                onContextMenu={(e) => {
                  e.preventDefault();
                  openMenu(l, { x: e.clientX, y: e.clientY }, false);
                }}
                onKeyDown={(e) => {
                  if (e.key === "ContextMenu" || (e.shiftKey && e.key === "F10")) {
                    e.preventDefault();
                    const r = (e.target as HTMLElement).getBoundingClientRect();
                    openMenu(l, { x: r.left, y: r.bottom + 4 }, true);
                  }
                }}
              >
                <PresetTile
                  label={l.name}
                  selected={selected}
                  disabled={!clipId}
                  title={!clipId ? NO_CLIP : selected ? `Remove ${l.name} from the clip` : `Apply ${l.name}`}
                  onClick={() => clipId && (selected ? edit({ type: "updateClip", clipId, lut: { type: "none" } }) : applyLut(clipId, l))}
                  canvas
                >
                  <Look before={before} after={look(`lut ${l.id} ${strength}`, { lut: { type: "file", id: l.id, name: l.name, strength } })} />
                </PresetTile>
              </div>
              {!lock && (
                // Over the bottom right corner of the tile's picture, which is as wide as the tile and in the canvas's shape.
                <span className="pointer-events-none absolute inset-x-0 top-0" style={{ aspectRatio: ratio }}>
                  <button
                    type="button"
                    tabIndex={-1}
                    aria-hidden
                    title="More"
                    onClick={(e) => {
                      const r = e.currentTarget.getBoundingClientRect();
                      openMenu(l, { x: r.left, y: r.bottom + 4 }, false);
                    }}
                    className="pointer-events-auto absolute right-1 bottom-1 flex h-5 w-5 items-center justify-center rounded-full bg-black/55 text-fg opacity-0 transition-opacity duration-[120ms] group-hover:opacity-100 hover:bg-black/75"
                  >
                    <Ellipsis size={12} />
                  </button>
                </span>
              )}
            </div>
          );
        })}
        {list !== null && luts.length === 0 && (
          <button
            type="button"
            {...lockedProps(lock)}
            onClick={lock ? undefined : () => void pickAndImportLut()}
            style={{ aspectRatio: ratio }}
            className="flex min-w-0 flex-col items-center justify-center gap-1 rounded-[10px] border border-dashed border-white/[.15] px-1 text-center text-[11px] text-muted transition-colors duration-[120ms] hover:border-white/30 hover:text-fg aria-disabled:cursor-not-allowed aria-disabled:opacity-40"
          >
            <Plus size={12} /> Import .cube
          </button>
        )}
      </PictureGrid>
      {menu && (
        <Menu
          label={`${menu.lut.name} LUT`}
          at={menu.at}
          keyboard={menu.keyboard}
          onClose={() => setMenu(null)}
          items={[{ label: "Move to Trash", danger: true, run: () => void removeLut(menu.lut) }]}
        />
      )}
    </section>
  );
}
