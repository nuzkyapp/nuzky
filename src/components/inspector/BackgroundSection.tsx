import { useEffect, useRef, useState } from "react";
import { pickFiles } from "../../lib/pick";
import { AlertTriangle, ChevronDown } from "lucide-react";
import { api, errorText, plainError } from "../../lib/api";
import { isKeyed } from "../../lib/chromaKey";
import { cutoutOf } from "../../lib/cutout";
import { aiLocked, patchBlur, setBackground, useEditor, useJobs } from "../../lib/store";
import type { Background, Clip } from "../../lib/types";
import { IMAGE_EXTENSIONS, importPaths } from "../panel/assets";
import { Button, ColorInput, Menu, ProgressBar, Section, Segmented, Slider, lockedProps, useLockReason } from "../ui";
import { AGENT_VISION_MODELS } from "../ModelQuestionDialog";
import { useFold } from "./folds";
import { JobRow } from "./MediaSections";

type Kind = Background["type"];

const DEFAULT_BLUR = 0.5;
/** The light left in a dimmed room that has no color of its own, as the engine draws it. */
const ROOM_LIGHT = "#99b8eb";
const DEFAULT_COLOR = "#1c1c1e";
const NONE: Background = { type: "none" };

const backgroundOf = (clip: Clip): Background => (clip.content.type === "media" ? (clip.content.background ?? NONE) : NONE);

const NAMES: Record<Kind, string> = { none: "None", blur: "Blur", color: "Color", image: "Image" };

/**
 * Blur or replace what is behind the person in one or more video and image clips. The person is found once per
 * file in the background; meanwhile the preview shows the clips as recorded and the section says how far it is.
 * `fold`: the section folds, as in a clip's Video tab, and says while folded how far finding the person is.
 */
export function BackgroundSection({ clips, fold = false }: { clips: Clip[]; fold?: boolean }) {
  const lock = useLockReason();
  const project = useEditor((s) => s.snap!.project);
  const ids = clips.map((c) => c.id);
  const backgrounds = clips.map(backgroundOf);
  const first = backgrounds[0] ?? NONE;
  const kind: Kind | null = backgrounds.every((b) => b.type === first.type) ? first.type : null;
  const own = new Set(clips.flatMap((c) => (c.content.type === "media" ? [c.content.assetId] : [])));
  // A picture is not put behind itself.
  const images = project.assets.filter((a) => a.kind === "image" && !a.emptyShot && !own.has(a.id));
  const paths = clips.flatMap((c) => {
    if (c.content.type !== "media" || backgroundOf(c).type === "none" || isKeyed(c) || cutoutOf(c)) return [];
    const assetId = c.content.assetId;
    return project.assets.filter((a) => a.id === assetId).map((a) => a.path);
  });
  const job = useJobs("matte", paths);
  // A chroma key or a marked object says itself what stays: the background fills the rest, without the person model.
  const on = clips.some((c) => backgroundOf(c).type !== "none" && !isKeyed(c) && !cutoutOf(c));
  const object = clips.every((c) => cutoutOf(c));
  const blurGone = clips.some((c) => backgroundOf(c).type === "blur" && isKeyed(c));
  const models = usePersonModel();
  const { waiting, nobody } = usePerson(paths, on && !!models?.downloaded && !job);
  const [menu, setMenu] = useState<{ x: number; y: number; keyboard: boolean } | null>(null);
  const picker = useRef<HTMLButtonElement>(null);

  const set = (background: Background, coalesce?: string) => setBackground(ids, background, coalesce);
  const importImage = async () => {
    if (aiLocked()) return;
    const picked = await pickFiles({ multiple: false, filters: [{ name: "Images", extensions: IMAGE_EXTENSIONS }] });
    if (typeof picked !== "string") return;
    const [assetId] = await importPaths([picked], undefined, { plugins: false });
    if (assetId) set({ type: "image", assetId });
  };
  const choose = (next: Kind) => {
    // Choosing again keeps the strength, colour or image already set.
    if (next === kind) return;
    if (next === "none") set(NONE);
    else if (next === "blur") set({ type: "blur", strength: DEFAULT_BLUR });
    else if (next === "color") set({ type: "color", color: DEFAULT_COLOR });
    else if (images.length > 0) set({ type: "image", assetId: images[images.length - 1].id });
    else void importImage();
  };

  const picture = first.type === "image" ? project.assets.find((a) => a.id === first.assetId) : undefined;
  const samePicture = backgrounds.every((b) => b.type === "image" && first.type === "image" && b.assetId === first.assetId);
  const openMenu = (keyboard: boolean) => {
    const r = picker.current?.getBoundingClientRect();
    if (r) setMenu({ x: r.right, y: r.bottom + 4, keyboard });
  };
  const unavailable = models?.unavailable ? plainError(models.unavailable) : null;
  const thumb = useEditor((s) => (picture ? s.thumbs[picture.id] : null));
  // Folded, the row still says what keeps the background from showing.
  const finding =
    job?.progress != null
      ? `finding the person${job.progress > 0 ? ` ${Math.round(job.progress * 100)}%` : ""}`
      : job?.failed != null
        ? "person not found"
        : on && unavailable
          ? "can't run here"
          : on && models && !models.downloaded
            ? "needs the person model"
            : waiting
              ? "waiting"
              : null;
  const said = kind === null ? "Mixed" : first.type === "blur" && kind === "blur" ? `Blur ${Math.round(first.strength * 100)} %` : NAMES[kind];
  const folding = useFold("background", [said, finding].filter(Boolean).join(" · "), backgrounds.some((b) => b.type !== "none"));

  return (
    <Section title="Background" fold={fold ? folding : undefined}>
      <Segmented
        label="Background"
        value={kind}
        onChange={choose}
        disabled={!!unavailable && !on && !clips.every((c) => isKeyed(c) || cutoutOf(c))}
        disabledReason={unavailable ?? undefined}
        options={[
          { id: "none", label: "None", title: object ? "What is on the tracks below shows through" : "The picture as recorded" },
          { id: "blur", label: "Blur", title: object ? "Blur what is cut out" : "Blur what is behind the person" },
          { id: "color", label: "Color", title: object ? "Put a color where the picture is cut out" : "Put a color behind the person" },
          { id: "image", label: "Image", title: object ? "Put an image where the picture is cut out" : "Put an image behind the person" },
        ]}
      />
      {kind === "blur" && first.type === "blur" && (
        <>
          <Slider
            label="Strength"
            mixed={backgrounds.some((b) => b.type !== "blur" || b.strength !== first.strength)}
            value={first.strength * 100}
            min={5}
            max={100}
            step={1}
            unit="%"
            format={(v) => String(Math.round(v))}
            onChange={(v) => patchBlur(ids, { strength: v / 100 }, `${ids.join(",")}:background-blur`)}
          />
          <Slider
            label="Dim the room"
            mixed={backgrounds.some((b) => b.type !== "blur" || (b.dim ?? 0) !== (first.dim ?? 0))}
            value={(first.dim ?? 0) * 100}
            min={0}
            max={100}
            step={1}
            unit="%"
            format={(v) => String(Math.round(v))}
            onChange={(v) => patchBlur(ids, { dim: v / 100 }, `${ids.join(",")}:background-dim`)}
          />
          {(first.dim ?? 0) > 0 && (
            <ColorInput
              label="Room light"
              value={first.tint ?? ROOM_LIGHT}
              mixed={backgrounds.some((b) => b.type !== "blur" || (b.tint ?? ROOM_LIGHT) !== (first.tint ?? ROOM_LIGHT))}
              onChange={(tint) => patchBlur(ids, { tint }, `${ids.join(",")}:background-tint`)}
            />
          )}
        </>
      )}
      {kind === "color" && first.type === "color" && (
        <ColorInput
          label="Color"
          value={first.color}
          mixed={backgrounds.some((b) => b.type !== "color" || b.color !== first.color)}
          onChange={(color) => set({ type: "color", color }, `${ids.join(",")}:background-color`)}
        />
      )}
      {kind === "image" && (
        <div className="flex items-center justify-between gap-2 text-[12px]">
          <span className="text-muted">Image</span>
          <button
            ref={picker}
            type="button"
            aria-haspopup="menu"
            aria-expanded={!!menu}
            title="Choose the image behind the person"
            aria-label={`Image behind the person: ${samePicture ? (picture?.name ?? "missing") : "several"}`}
            onClick={(e) => openMenu(e.detail === 0)}
            {...lockedProps(lock)}
            className="-mr-1.5 inline-flex h-6 min-w-0 items-center gap-1 rounded-md px-1.5 text-fg transition-colors duration-[120ms] ease-out hover:bg-white/[.08] aria-disabled:cursor-not-allowed aria-disabled:opacity-40 aria-disabled:hover:bg-transparent"
          >
            {samePicture && thumb && <img src={thumb} alt="" className="h-5 w-8 shrink-0 rounded-[5px] object-cover shadow-[inset_0_0_0_1px_rgb(255_255_255/.18)]" />}
            <span className="truncate">{samePicture ? (picture?.name ?? "Missing image") : "—"}</span>
            <ChevronDown size={13} className="shrink-0 text-muted" />
          </button>
        </div>
      )}
      {menu && (
        <Menu
          label="Image behind the person"
          at={{ x: menu.x, y: menu.y, align: "end" }}
          keyboard={menu.keyboard}
          onClose={() => {
            setMenu(null);
            requestAnimationFrame(() => picker.current?.focus());
          }}
          items={[
            ...images.map((a) => ({ label: a.name, checked: samePicture && first.type === "image" && first.assetId === a.id, run: () => set({ type: "image", assetId: a.id }) })),
            ...(images.length > 0 ? (["separator"] as const) : []),
            { label: "Import image…", run: () => void importImage() },
          ]}
        />
      )}
      {blurGone && (
        <p role="status" className="text-[12px] text-muted">
          Chroma key already takes out what Blur would blur. Choose Color or Image.
        </p>
      )}
      {on && unavailable && (
        <p role="status" className="flex items-start gap-1.5 text-[12px] text-muted">
          <AlertTriangle size={14} className="mt-px shrink-0 text-warn" />
          {unavailable}
        </p>
      )}
      {on && !unavailable && models && !models.downloaded && <GetPersonModel models={models} what="the person model" set="background" />}
      <JobRow kind="matte" assetIds={paths} doing="Finding the person" failed="The person could not be found" meanwhile="The clip shows as recorded; choose None to export it." />
      {waiting && (
        <p role="status" className="text-[12px] text-muted">
          Waiting to find the person
        </p>
      )}
      {!job && nobody && (
        <p role="status" className="flex items-start gap-1.5 text-[12px] text-muted">
          <AlertTriangle size={14} className="mt-px shrink-0 text-warn" />
          No person was found, so the clip shows and exports as recorded.
        </p>
      )}
    </Section>
  );
}

/** Whether these files wait for the person to be found while no job runs for them yet, as when another file is first, and
 * whether one of them was found to have nobody in it. */
function usePerson(paths: string[], wanted: boolean) {
  const [[missing, empty], setFound] = useState<[string[], string[]]>([[], []]);
  const finished = useEditor((s) => Object.values(s.jobs).filter((j) => j.kind === "matte" && j.status !== "running").length);
  const key = paths.join("\n");
  useEffect(() => {
    if (!wanted) return;
    let current = true;
    api
      .mattesMissing()
      .then((found) => current && setFound(found))
      .catch(() => current && setFound([[], []]));
    return () => {
      current = false;
    };
  }, [wanted, key, finished]);
  // A file still being looked through counts as empty until its first person.
  return { waiting: wanted && paths.some((p) => missing.includes(p)), nobody: wanted && paths.some((p) => empty.includes(p) && !missing.includes(p)) };
}

/** What finding the person still has to download, with Download, or how far that is. */
export function GetPersonModel({ models, what, set }: { models: NonNullable<ReturnType<typeof usePersonModel>>; what: string; set: "background" | "person" }) {
  const toast = useEditor((s) => s.toast);
  const download = () => api.startVisionModels(false, set).catch((e) => toast({ kind: "error", text: errorText(e) }));
  return (
    <div role="status" className="flex items-center justify-between gap-2 text-[12px] text-muted">
      {models.downloading !== null ? (
        <div className="flex flex-1 flex-col gap-1.5">
          <span className="tabular">
            Downloading {what}
            {models.downloading > 0 && ` · ${Math.round(models.downloading * 100)}%`}
          </span>
          <ProgressBar value={models.downloading} label={`Downloading ${what}`} />
        </div>
      ) : (
        <>
          <span>
            Showing and exporting it needs {what} ({models.sizeMb} MB)
          </span>
          <Button className="h-7 px-2.5 text-[12px]" onClick={download}>
            Download
          </Button>
        </>
      )}
    </div>
  );
}

/** The downloads that bring each set, by label: its own and those with the same files. */
const DOWNLOADS = { background: ["Person model", "Person models", AGENT_VISION_MODELS], person: ["Person models", AGENT_VISION_MODELS] };

/** Whether the models of `set` can run and are installed, and how far their download is; checked again after any download and after an export. */
export function usePersonModel(set: "background" | "person" = "background") {
  const [status, setStatus] = useState<{ sizeMb: number; downloaded: boolean; unavailable: string | null } | null>(null);
  const downloading = useEditor((s) => {
    const job = Object.values(s.jobs).find((j) => j.kind === "vision-models" && j.status === "running" && DOWNLOADS[set].includes(j.label));
    return job ? job.progress : null;
  });
  const busy = downloading !== null;
  const ended = useEditor((s) => Object.values(s.jobs).filter((j) => (j.kind === "export" || j.kind === "vision-models") && j.status !== "running").length);
  useEffect(() => {
    if (busy) return;
    let current = true;
    api
      .visionModels(set)
      .then((s) => current && setStatus(s))
      .catch(() => current && setStatus(null));
    return () => {
      current = false;
    };
  }, [busy, ended, set]);
  return status && { ...status, downloading };
}
