import { useRef, useState } from "react";
import { pickFiles } from "../../lib/pick";
import { Layers2, Plus } from "lucide-react";
import { useShallow } from "zustand/react/shallow";
import { AI_EDITING, aiLocked, currentEpoch, useEditor, useLockWhy } from "../../lib/store";
import { IMAGE_EXTENSIONS, KindIcon, VIDEO_EXTENSIONS, addOverlay, importPaths } from "../panel/assets";
import { Menu, lockedProps } from "../ui";

const TITLE = "Put a video or picture over the video";

async function importOverlay() {
  if (aiLocked()) return;
  const epoch = currentEpoch();
  const picked = await pickFiles({ multiple: true, filters: [{ name: "Video and images", extensions: [...VIDEO_EXTENSIONS, ...IMAGE_EXTENSIONS] }] });
  if (!picked || currentEpoch() !== epoch) return;
  const startUs = Math.round(useEditor.getState().timeUs);
  await importPaths(Array.isArray(picked) ? picked : [picked], { trackId: null, startUs, replaceId: null, over: "overlay" });
}

/** Overlay in the header of the empty lane above the main track: a video or picture of the project, or one imported, goes over the video at the playhead. */
export function OverlayButton({ locked }: { locked: boolean }) {
  const lockWhy = useLockWhy();
  const lock = locked ? (lockWhy ?? AI_EDITING) : null;
  const button = useRef<HTMLButtonElement>(null);
  const [menu, setMenu] = useState<{ x: number; y: number; keyboard: boolean } | null>(null);
  const pictures = useEditor(useShallow((s) => s.snap?.project.assets.filter((a) => a.kind !== "audio" && !a.emptyShot && !s.snap?.missing.includes(a.id)) ?? []));
  return (
    <>
      <button
        ref={button}
        type="button"
        data-overlay-button
        title={TITLE}
        aria-haspopup="menu"
        aria-expanded={!!menu}
        onClick={(e) => {
          const r = e.currentTarget.getBoundingClientRect();
          setMenu({ x: r.left, y: r.bottom + 4, keyboard: e.detail === 0 });
        }}
        {...lockedProps(lock)}
        className="flex h-5 items-center gap-1.5 rounded-[5px] px-1 text-[13px] font-medium text-muted transition-colors duration-[120ms] ease-out hover:bg-white/[.08] hover:text-fg aria-expanded:bg-white/[.08] aria-expanded:text-fg aria-disabled:cursor-not-allowed aria-disabled:opacity-40 aria-disabled:hover:bg-transparent aria-disabled:hover:text-muted"
      >
        <Layers2 size={16} className="shrink-0" />
        Overlay
      </button>
      {menu && (
        <Menu
          label="Overlay"
          at={menu}
          keyboard={menu.keyboard}
          onClose={(chose) => {
            setMenu(null);
            if (!chose) button.current?.focus({ preventScroll: true });
          }}
          items={[
            { label: "Import media…", icon: <Plus size={15} />, run: () => void importOverlay(), disabled: lock },
            ...(pictures.length > 0 ? (["separator"] as const) : []),
            ...pictures.map((a) => ({ label: a.name, icon: <KindIcon kind={a.kind} size={15} />, run: () => void addOverlay(a.id), disabled: lock })),
          ]}
        />
      )}
    </>
  );
}
