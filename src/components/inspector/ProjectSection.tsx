import { useMemo, type ReactNode } from "react";
import { Captions, Check, ChevronDown, Film, ImagePlus, Music, Scissors, ZoomIn, type LucideIcon } from "lucide-react";
import { useBeats } from "../../lib/beats";
import { openCover } from "../../lib/cover";
import { formatLabel } from "../../lib/presets";
import { captionsOf, counted, coversOf, musicClipOf, soundsOf, speechStatus, transcribed, zoomedClips } from "../../lib/projectStatus";
import { useSounds } from "../../lib/sounds";
import { useTranscriptView } from "../../lib/speech";
import { projectDuration, useEditor, type PanelTab } from "../../lib/store";
import { formatLength } from "../../lib/time";
import type { Project, TranscriptView } from "../../lib/types";
import { AiLock, Button, ColorInput, Section, Segmented, Slider, lockedProps, tabIds, useLockReason } from "../ui";
import { InspectorHeader } from "./Header";

const DEFAULT_BLUR = 0.5;

let waiting = 0;

/**
 * Focuses the control once it shows: a library tab mounts on the next render, the Transcript's buttons only once
 * the transcript arrives. Gives up when another step is pressed or the user moves the focus meanwhile.
 */
function focusWhenShown(selector: string) {
  const mine = ++waiting;
  const from = document.activeElement;
  const until = performance.now() + 3000;
  const look = () => {
    const now = document.activeElement;
    // Losing the focus counts only when the step's own button went (the cover editor replaces the inspector): a click
    // on empty space also leaves the focus on the body.
    if (mine !== waiting || (now !== from && !(now === document.body && !from?.isConnected))) return;
    const target = document.querySelector<HTMLElement>(selector);
    if (target) target.focus();
    else if (performance.now() < until) requestAnimationFrame(look);
  };
  requestAnimationFrame(look);
}

/** Each control exists once: a step opens the library tab that has it and focuses it there. */
function reach(tab: PanelTab, selector = `#${tabIds("library", tab).tab}`) {
  useEditor.setState({ panelTab: tab });
  focusWhenShown(selector);
}

function Step({ icon: Icon, done, title, detail, children }: { icon: LucideIcon; done?: boolean; title: string; detail?: string; children?: ReactNode }) {
  return (
    <li className="flex min-h-10 items-center gap-2.5 [@media(max-height:720px)]:min-h-9">
      {done ? <Check size={16} className="shrink-0 text-ok" aria-hidden /> : <Icon size={16} className="shrink-0 text-muted" aria-hidden />}
      <div className="flex min-w-0 flex-1 flex-col leading-[17px]">
        <span className="text-fg">
          {title}
          {done && <span className="sr-only">, done</span>}
        </span>
        {detail && <span className="tabular line-clamp-2 text-[12px] text-muted">{detail}</span>}
      </div>
      {children}
    </li>
  );
}

const STEP_BUTTON = "h-7 min-w-[76px] shrink-0 px-2.5 text-[12px]";

/** What the button of a speech step says, and what it opens Transcript on. */
const SPEECH_BUTTONS = {
  open: { text: "Open", variant: "plain", label: "Open Transcript", title: undefined, control: undefined },
  transcribe: { text: "Transcribe", variant: "primary", label: "Transcribe the timeline", title: "Open Transcript to recognise what is said", control: "[data-transcribe]" },
  cleanUp: { text: "Clean up", variant: "primary", label: "Clean up speech", title: "Open Transcript to remove retakes and pauses", control: "[data-remove-retakes]" },
} as const;

function SpeechStep({ project, view, error }: { project: Project; view: TranscriptView | null; error: string | null }) {
  const { detail, done, next } = speechStatus(project, view, error);
  const button = next && SPEECH_BUTTONS[next];
  return (
    <Step icon={Scissors} done={done} title="Speech" detail={detail}>
      {button && (
        <Button variant={button.variant} className={STEP_BUTTON} aria-label={button.label} title={button.title} onClick={() => reach("transcript", button.control)}>
          {button.text}
        </Button>
      )}
    </Step>
  );
}

function ProjectStatus({ project }: { project: Project }) {
  const captions = useMemo(() => captionsOf(project), [project]);
  const zoomed = useMemo(() => zoomedClips(project), [project]);
  const sounds = useMemo(() => soundsOf(project), [project]);
  const music = useMemo(() => musicClipOf(project), [project]);
  const covers = coversOf(project);
  const { view, error } = useTranscriptView();
  const heard = transcribed(view);
  const empty = projectDuration(project) <= 0;
  const openAudio = (tab: "project" | "music", selector?: string) => {
    useSounds.setState({ tab });
    reach("audio", selector);
  };
  return (
    <Section>
      <ul aria-label="Project status" className="-my-1 flex flex-col">
        <SpeechStep project={project} view={view} error={error} />
        <Step icon={Captions} done={captions.count > 0} title="Captions" detail={captions.count ? counted(captions.count, "caption") + (captions.style ? ` · ${captions.style}` : "") : "None"}>
          <Button
            variant="plain"
            className={STEP_BUTTON}
            aria-label={captions.count ? "Edit captions" : "Add captions"}
            title={captions.count ? "Open Captions" : "Open Captions to generate them"}
            onClick={() => (captions.count ? reach("captions") : reach("captions", "[data-generate-captions]"))}
          >
            {captions.count ? "Edit" : "Add"}
          </Button>
        </Step>
        {/* Suggesting again would scale the zoomed pieces once more. */}
        {zoomed ? (
          <Step icon={ZoomIn} done title="Zooms" detail={counted(zoomed, "zoomed clip")} />
        ) : (
          <Step icon={ZoomIn} title="Zooms" detail={heard ? "None" : "Needs a transcript"}>
            <Button
              variant="plain"
              className={STEP_BUTTON}
              aria-label="Suggest zooms"
              disabled={!heard}
              disabledReason="Transcribe the timeline first"
              title="Open Transcript to zoom in on the sentences said with emphasis"
              onClick={() => reach("transcript", "[data-suggest-zooms]")}
            >
              Suggest
            </Button>
          </Step>
        )}
        <Step icon={Music} done={sounds.length > 0} title="Music" detail={sounds.length === 1 ? sounds[0] : sounds.length ? counted(sounds.length, "sound") : "None"}>
          {music && (
            <Button
              variant="plain"
              className={STEP_BUTTON}
              aria-label="Cut to beat"
              title={`Cut the video to the beat of ${music.name}`}
              onClick={() => {
                useBeats.setState({ reveal: music.clipId });
                useEditor.getState().select([music.clipId]);
              }}
            >
              Cut to beat
            </Button>
          )}
          {sounds.length ? (
            <Button variant="plain" className={STEP_BUTTON} aria-label="Edit music" title="Open the sounds in the project" onClick={() => openAudio("project")}>
              Edit
            </Button>
          ) : (
            <Button variant="plain" className={STEP_BUTTON} aria-label="Add music" title="Open free music in Audio" onClick={() => openAudio("music", 'input[placeholder="Search free music"]')}>
              Add
            </Button>
          )}
        </Step>
        <Step icon={ImagePlus} done={covers.done} title="Cover" detail={covers.detail}>
          <Button
            variant="plain"
            className={STEP_BUTTON}
            disabled={empty}
            disabledReason="Add a clip to the timeline first"
            aria-label={covers.formats.length ? "Edit the cover" : "Make a cover"}
            title={covers.formats.length ? "Open the cover editor" : "Open the cover editor to make one"}
            onClick={() => {
              openCover(covers.formats[0]?.id);
              focusWhenShown(covers.formats.length ? '[role=group][aria-label="Cover format"] [aria-pressed=true]' : "[data-make-cover-ai]");
            }}
          >
            {covers.formats.length ? "Edit" : "Make"}
          </Button>
        </Step>
      </ul>
    </Section>
  );
}

function ProjectSettings() {
  const lock = useLockReason();
  const canvas = useEditor((s) => s.snap!.project.canvas);
  const edit = useEditor((s) => s.edit);
  // Size comes from the latest confirmed canvas, so a Ratio change made a moment ago is kept.
  const setCanvas = (patch: { background?: string; backgroundBlur?: number }, key?: string) =>
    edit((p) => ({ type: "setCanvas", width: p.canvas.width, height: p.canvas.height, ...patch }), key);
  const blur = canvas.backgroundBlur > 0;
  return (
    <>
      <Section title="Format" bare>
        {/* Opens Ratio under the preview, which stays the one control for the format. */}
        <button
          type="button"
          aria-haspopup="menu"
          title="Change the canvas ratio"
          onClick={() => useEditor.setState({ ratioOpen: true })}
          {...lockedProps(lock)}
          className="tabular flex h-8 items-center justify-between gap-2 rounded-lg border border-white/[.08] bg-white/[.055] px-2.5 text-[13px] text-fg transition-colors duration-[120ms] ease-out hover:bg-white/[.08] aria-disabled:cursor-not-allowed aria-disabled:opacity-40 aria-disabled:hover:bg-white/[.055]"
        >
          {formatLabel(canvas.width, canvas.height)} · {canvas.width}×{canvas.height}
          <ChevronDown size={14} className="shrink-0 text-muted" />
        </button>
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

export function ProjectSection() {
  const project = useEditor((s) => s.snap!.project);
  const { fps } = project.canvas;
  // Its length, format and background are the open timeline's.
  const timeline = useEditor((s) => (s.snap!.timelines.length > 1 ? s.snap!.timelines.find((t) => t.open)?.name : undefined));
  return (
    <>
      <InspectorHeader icon={Film} title={timeline ?? "Project"} detail={`${formatLength(projectDuration(project))} · ${fps} fps`} />
      <div className="scroll-shown min-h-0 flex-1 overflow-y-auto">
        {/* The steps only open the tab that does the work; that tab is locked while the AI edits. */}
        <ProjectStatus project={project} />
        <AiLock>
          <ProjectSettings />
        </AiLock>
      </div>
    </>
  );
}
