import { useMemo } from "react";
import { Film } from "lucide-react";
import { FORMATS, canvasSize, sameRatio } from "../../lib/presets";
import { useSounds } from "../../lib/sounds";
import { openLibrary, projectDuration, useAiLocked, useEditor } from "../../lib/store";
import { formatLength } from "../../lib/time";
import { isRecordedVoiceover } from "../../lib/voiceover";
import type { Project } from "../../lib/types";
import { FRAME_RATES } from "../ExportDialog";
import { AiLock, Button, ColorInput, Section, Segmented, Slider, tabIds } from "../ui";
import { BODY, InspectorHeader } from "./Header";

const DEFAULT_BLUR = 0.5;

function focusWhenShown(selector: string) {
  const from = document.activeElement;
  const until = performance.now() + 3000;
  const look = () => {
    if (document.activeElement !== from) return;
    const target = document.querySelector<HTMLElement>(selector);
    if (target) target.focus();
    else if (performance.now() < until) requestAnimationFrame(look);
  };
  requestAnimationFrame(look);
}

function soundsOf(project: Project) {
  return project.tracks
    .filter((t) => t.kind === "audio")
    .flatMap((t) => t.clips)
    .flatMap((c) => {
      const content = c.content;
      const asset = content.type === "media" ? project.assets.find((a) => a.id === content.assetId) : undefined;
      return asset?.kind === "audio" && !isRecordedVoiceover(asset) ? [asset.name] : [];
    });
}

function Row({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <div className="flex flex-col gap-1">
      <span className="text-[12px] leading-4 text-muted">{label}</span>
      {children}
    </div>
  );
}

function ProjectSettings() {
  const canvas = useEditor((s) => s.snap!.project.canvas);
  const edit = useEditor((s) => s.edit);
  // Built from the latest confirmed canvas, so a change made a moment ago, here or in Ratio, is kept.
  const setCanvas = (patch: { background?: string; backgroundBlur?: number }, key?: string) =>
    edit((p) => ({ type: "setCanvas", width: p.canvas.width, height: p.canvas.height, ...patch }), key);
  const blur = canvas.backgroundBlur > 0;
  return (
    <>
      <Section>
        <Row label="Aspect ratio">
          <Segmented
            label="Aspect ratio"
            value={FORMATS.find((f) => sameRatio(f, canvas))?.label ?? null}
            onChange={(label) => {
              const format = FORMATS.find((f) => f.label === label)!;
              edit((p) => (sameRatio(format, p.canvas) ? null : { type: "setCanvas", ...canvasSize(format, Math.min(p.canvas.width, p.canvas.height)) }));
            }}
            options={FORMATS.map((f) => ({ id: f.label, label: f.label, title: f.hint }))}
          />
        </Row>
        <Row label="Frame rate">
          <Segmented
            label="Frame rate"
            compact
            value={FRAME_RATES.includes(canvas.fps) ? canvas.fps : null}
            onChange={(fps) => edit((p) => (p.canvas.fps === fps ? null : { type: "setCanvas", width: p.canvas.width, height: p.canvas.height, fps }))}
            options={FRAME_RATES.map((f) => ({ id: f, label: `${f}`, title: `${f} fps` }))}
          />
        </Row>
        <div className="flex min-h-7 items-center justify-between gap-2">
          <span className="text-[12px] text-muted">Size</span>
          <span className="tabular text-[13px] text-fg">
            {canvas.width} × {canvas.height}
          </span>
        </div>
      </Section>
      <Section title="Background">
        <Segmented
          label="Background"
          value={blur ? "blur" : "color"}
          onChange={(v) => setCanvas({ backgroundBlur: v === "blur" ? DEFAULT_BLUR : 0 })}
          options={[
            { id: "color", label: "Color", title: "Fill empty space with a color" },
            { id: "blur", label: "Blur", title: "Fill empty space with a blurred copy of the video" },
          ]}
        />
        {blur ? (
          <Slider
            label="Strength"
            value={canvas.backgroundBlur * 100}
            min={5}
            max={100}
            step={1}
            unit="%"
            format={(v) => String(Math.round(v))}
            onChange={(v) => setCanvas({ backgroundBlur: v / 100 }, "canvas-blur")}
          />
        ) : (
          <ColorInput label="Color" value={canvas.background} onChange={(v) => setCanvas({ background: v }, "canvas-bg")} />
        )}
      </Section>
    </>
  );
}

function MusicSection({ project }: { project: Project }) {
  const sounds = useMemo(() => soundsOf(project), [project]);
  const open = (tab: "project" | "music", selector: string) => {
    useSounds.setState({ tab });
    openLibrary("audio");
    focusWhenShown(selector);
  };
  return (
    <Section title="Music">
      <div className="flex min-h-7 items-center justify-between gap-2">
        <span className={`truncate text-[13px] ${sounds.length ? "text-fg" : "text-muted"}`}>{sounds.length === 1 ? sounds[0] : sounds.length ? `${sounds.length} sounds` : "None"}</span>
        {sounds.length ? (
          <Button variant="plain" className="h-7 shrink-0 px-2.5 text-[12px]" aria-label="Edit music" title="Open the sounds in the project" onClick={() => open("project", `#${tabIds("library", "audio").tab}`)}>
            Edit
          </Button>
        ) : (
          <Button variant="plain" className="h-7 shrink-0 px-2.5 text-[12px]" aria-label="Add music" title="Open free music in Audio" onClick={() => open("music", 'input[placeholder="Search free music"]')}>
            Add
          </Button>
        )}
      </div>
    </Section>
  );
}

export function ProjectSection() {
  const project = useEditor((s) => s.snap!.project);
  const { fps } = project.canvas;
  const locked = useAiLocked();
  return (
    <>
      <InspectorHeader icon={Film} title="Project" detail={`${formatLength(projectDuration(project))} · ${fps} fps`} />
      <div data-ai-dim={locked || undefined} className={BODY}>
        <AiLock>
          <ProjectSettings />
        </AiLock>
        <MusicSection project={project} />
      </div>
    </>
  );
}
