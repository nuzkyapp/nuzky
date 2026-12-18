import { useEffect, useRef, useState } from "react";
import { useShallow } from "zustand/react/shallow";
import { open } from "@tauri-apps/plugin-dialog";
import { AlertTriangle, Film, Link2, MinusCircle } from "lucide-react";
import { api, plainError } from "../../lib/api";
import { formatLength } from "../../lib/time";
import { useEditor } from "../../lib/store";
import { useStyle } from "../../lib/style";
import {
  type TemplateMode,
  addToStyle,
  answerRights,
  chooseAnother,
  installYtdlp,
  leftOut,
  measure,
  previewStyle,
  toggleRule,
  cutProjectLikeIt,
  useTemplate,
} from "../../lib/template";
import { AiLock, Button, Checkbox, ProgressBar } from "../ui";
import { Rights } from "../YoutubeDialog";

const VIDEO_EXTENSIONS = ["mp4", "mov", "m4v", "mkv", "webm", "avi", "mts"];

/** "Zoom and Captions", "Pauses, Zoom and Captions". */
const listed = (names: string[]) => (names.length < 2 ? names.join("") : `${names.slice(0, -1).join(", ")} and ${names[names.length - 1]}`);

function Footer({ children, note }: { children: React.ReactNode; note?: string }) {
  return (
    <div className="mt-6 flex shrink-0 items-center gap-2 border-t border-white/[.08] pt-4">
      <p className="flex-1 text-[12px] text-muted">{note}</p>
      {children}
    </div>
  );
}

function Problem({ error }: { error: string }) {
  const ytdlp = /^YTDLP_(MISSING|OUTDATED)/.test(error);
  const installing = useTemplate((s) => s.installing);
  return (
    <div className="mt-4 flex items-start gap-2 text-[12px] text-fg" role="alert">
      <AlertTriangle size={14} className="mt-px shrink-0 text-danger" />
      <span className="min-w-0 flex-1">
        {ytdlp
          ? installing !== null
            ? `Downloading yt-dlp… ${Math.round(installing * 100)}%`
            : "Videos from YouTube come through yt-dlp, a free tool. Nuzky can download it for you."
          : plainError(error)}
      </span>
      {ytdlp && installing === null && (
        <Button variant="primary" className="h-7 shrink-0 text-[12px]" onClick={() => void installYtdlp()}>
          Download yt-dlp
        </Button>
      )}
      {ytdlp && installing !== null && (
        <Button className="h-7 shrink-0 text-[12px]" onClick={() => void api.soundCancel("yt-dlp")}>
          Stop
        </Button>
      )}
    </div>
  );
}

/** A file or a YouTube link to measure. */
function Choose({ mode }: { mode: TemplateMode }) {
  const [link, setLink] = useState("");
  const rights = useTemplate((s) => s.rights);
  const error = useTemplate((s) => s.error);
  const chooseFile = async () => {
    const picked = await open({ multiple: false, filters: [{ name: "Video", extensions: VIDEO_EXTENSIONS }] });
    if (typeof picked === "string") void measure({ path: picked }, mode);
  };
  return (
    <div className="flex flex-col items-center gap-4 px-6 py-6 text-center">
      <p className="max-w-[460px] text-[13px] text-muted">
        Nuzky measures how a finished video is cut, here on this computer: its shots, pauses, zooms, captions and music. Nothing of the video itself goes into yours.
      </p>
      <Button pill variant="primary" data-autofocus onClick={() => void chooseFile()}>
        Choose a video…
      </Button>
      <form
        className="flex w-full max-w-[420px] items-center gap-2"
        onSubmit={(e) => {
          e.preventDefault();
          void measure({ link }, mode);
        }}
      >
        <span className="relative flex h-8 min-w-0 flex-1 items-center">
          <Link2 size={14} className="pointer-events-none absolute left-2.5 text-muted" />
          <input
            type="text"
            inputMode="url"
            value={link}
            placeholder="Or paste a YouTube link"
            aria-label="Link to a YouTube video"
            spellCheck={false}
            autoComplete="off"
            onChange={(e) => setLink(e.target.value)}
            className="h-8 w-full text-ellipsis rounded-lg border border-white/[.08] bg-white/[.055] pl-8 pr-2 text-[13px] text-fg outline-none placeholder:text-muted focus:border-accent"
          />
        </span>
        <Button type="submit" className="h-8 px-3" disabled={!link.trim()} disabledReason="Paste a link first">
          Measure
        </Button>
      </form>
      {rights && (
        <div className="w-full text-left">
          <Rights onAnswer={(agree) => void answerRights(agree)} />
        </div>
      )}
      {error && (
        <div className="w-full text-left">
          <Problem error={error} />
        </div>
      )}
    </div>
  );
}

/** The video while it is measured: its phase and percentage, and Stop. */
function Measuring({ jobId }: { jobId: string }) {
  const job = useEditor((s) => s.jobs[jobId]);
  const name = useTemplate((s) => s.source?.name ?? "The video");
  const progress = job?.progress ?? 0;
  return (
    <>
      <div className="flex items-center gap-3 py-2">
        <Film size={16} className="shrink-0 text-muted" />
        <span className="min-w-0 flex-1 truncate text-[13px] font-medium text-fg" title={name}>
          {name}
        </span>
        <div className="flex w-[240px] shrink-0 flex-col gap-1.5 text-[12px]" aria-live="polite">
          <span className="flex justify-between gap-2 text-fg">
            <span className="truncate">{job?.phase ?? "Starting"}</span>
            {progress > 0 && <span className="tabular text-muted">{Math.round(progress * 100)}%</span>}
          </span>
          <ProgressBar value={progress} label={`Measuring ${name}`} />
        </div>
      </div>
      <Footer note="Keeps running if you close this.">
        <Button pill data-autofocus onClick={() => void api.cancelJob(jobId)}>
          Stop
        </Button>
      </Footer>
    </>
  );
}

/** What the video taught, each thing with a checkbox, and what it could not measure. */
function Measured({ mode }: { mode: TemplateMode }) {
  const view = useTemplate((s) => s.view)!;
  const leaveOut = useTemplate(useShallow((s) => leftOut(s, mode)));
  const busy = useTemplate((s) => s.busy);
  // Said only while the style is still the version adding made: Undo or any later change takes it back.
  // Said only in the panel whose rules were added, while the style is still the version adding made.
  const addedAt = useTemplate((s) => s.added);
  const styleVersion = useStyle((s) => s.view?.version ?? null);
  const added = addedAt !== null && addedAt.mode === mode && addedAt.version === styleVersion;
  const current = useEditor((s) => s.snap?.project.template?.name ?? null);
  const kept = view.rules.filter((r) => !leaveOut.includes(r.title)).length;
  const none = kept === 0 ? "Turn on at least one thing" : undefined;
  const shape = view.rules.find((r) => r.title === "Format and length")?.summary.split(",")[0];
  const length = view.measuredUs < view.durationUs ? `first ${formatLength(view.measuredUs)} of ${formatLength(view.durationUs)} measured` : formatLength(view.durationUs);
  const note = added ? "Added to your style." : mode === "project" && current && current !== view.name ? `Replaces ${current} as this project's template.` : undefined;
  return (
    <>
      <div className="mb-3 flex shrink-0 items-center gap-3">
        <Film size={16} className="shrink-0 text-muted" />
        <span className="min-w-0 truncate text-[13px] font-semibold text-fg" title={view.name}>
          {view.name}
        </span>
        <span className="tabular shrink-0 text-[12px] text-muted">{[shape, length].filter(Boolean).join(" · ")}</span>
        <span className="flex-1" />
        <Button className="h-7 shrink-0 px-2.5 text-[12px]" onClick={chooseAnother}>
          Choose another…
        </Button>
      </div>
      <ul aria-label="What it teaches" className="scroll-shown flex min-h-0 flex-col overflow-y-auto">
        {view.rules.map((rule) => {
          const on = !leaveOut.includes(rule.title);
          return (
            <li key={rule.title} className="border-b border-white/[.06] py-2 last:border-b-0">
              <Checkbox label={rule.title} checked={on} onChange={(v) => toggleRule(rule.title, v, mode)}>
                <span className="flex min-w-0 flex-col">
                  <span className={`text-[13px] font-medium ${on ? "text-fg" : "text-muted"}`}>{rule.title}</span>
                  <span className="text-[12px] text-muted">{rule.summary}</span>
                </span>
              </Checkbox>
            </li>
          );
        })}
        {view.unmeasured.map((gap, i) => (
          <li key={gap.title} className={`flex items-start gap-3 py-2 text-[12px] ${i === 0 ? "mt-3" : ""}`}>
            <MinusCircle size={16} className="mt-px shrink-0 text-muted" aria-label="Not measured" />
            <span className="flex min-w-0 flex-col">
              <span className="text-[13px] text-muted">{gap.title}</span>
              <span className="text-muted">{gap.why}</span>
            </span>
          </li>
        ))}
      </ul>
      <Footer note={note}>
        <AiLock>
          {mode === "project" ? (
            <>
              <Button pill disabled={busy || !!none} disabledReason={none} onClick={() => void previewStyle(mode)}>
                Add to my style…
              </Button>
              <Button pill variant="primary" data-autofocus disabled={busy || !!none} disabledReason={none} onClick={() => void cutProjectLikeIt()}>
                Use for this project
              </Button>
            </>
          ) : (
            <Button pill variant={added ? "secondary" : "primary"} data-autofocus disabled={busy || !!none} disabledReason={none} onClick={() => void previewStyle(mode)}>
              Add to my style…
            </Button>
          )}
        </AiLock>
      </Footer>
    </>
  );
}

/** The style as adding would make it, and what changes, before it is added. */
function Preview() {
  const preview = useTemplate((s) => s.preview)!;
  const view = useTemplate((s) => s.view)!;
  const busy = useTemplate((s) => s.busy);
  const kept = view.rules.map((r) => r.title).filter((t) => !preview.leaveOut.includes(t));
  const named = (titles: string[]) => listed(titles.map((t) => t.toLowerCase()));
  const added = kept.filter((t) => !preview.replaces.includes(t));
  const changes = [added.length > 0 && `Adds ${named(added)}`, preview.replaces.length > 0 && `replaces your ${named(preview.replaces)}`].filter(Boolean).join("; ");
  return (
    <>
      <p className="mb-3 shrink-0 text-[13px] text-fg">{changes.charAt(0).toUpperCase() + changes.slice(1)}.</p>
      <section aria-label="EDIT.md as it would be" className="flex min-h-[160px] flex-1 flex-col gap-1.5">
        <span className="text-[12px] text-muted">EDIT.md, the style the AI will follow</span>
        <pre
          tabIndex={0}
          className="min-h-0 flex-1 overflow-auto whitespace-pre-wrap rounded-xl bg-black/25 p-4 font-mono text-[12.5px] leading-[1.55] text-fg shadow-[inset_0_0_0_1px_rgb(255_255_255/.08)] outline-none focus-visible:shadow-[inset_0_0_0_1px_var(--color-accent)]"
        >
          {preview.text}
        </pre>
      </section>
      <Footer note="Versions on Your style can bring back the style as it was.">
        <Button pill onClick={() => useTemplate.setState({ preview: null })}>
          Back
        </Button>
        <AiLock>
          <Button pill variant="primary" data-autofocus disabled={busy} onClick={() => void addToStyle()}>
            Add to my style
          </Button>
        </AiLock>
      </Footer>
    </>
  );
}

/** Measures a finished video and uses what it teaches: for the open project, or in the style. */
export function TemplatePanel({ mode }: { mode: TemplateMode }) {
  const jobId = useTemplate((s) => s.jobId);
  const running = useEditor((s) => (jobId ? s.jobs[jobId]?.status === "running" : false));
  const view = useTemplate((s) => s.view);
  // A preview made in the other panel is not this panel's to confirm.
  const preview = useTemplate((s) => (s.preview?.mode === mode ? s.preview : null));
  const error = useTemplate((s) => s.error);
  const panel = useRef<HTMLDivElement>(null);
  const step = running && jobId ? "measuring" : preview && view ? "preview" : view && !error ? "measured" : "choose";
  useEffect(() => {
    const lost = !document.activeElement || document.activeElement === document.body || !panel.current?.contains(document.activeElement);
    if (lost) panel.current?.querySelector<HTMLElement>("[data-autofocus]")?.focus();
  }, [step]);
  return (
    <div ref={panel} className="flex min-h-0 flex-1 flex-col">
      {step === "measuring" && jobId ? <Measuring jobId={jobId} /> : step === "preview" ? <Preview /> : step === "measured" ? <Measured mode={mode} /> : <Choose mode={mode} />}
    </div>
  );
}
