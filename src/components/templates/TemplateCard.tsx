import { useEffect, useRef, useState, type FocusEvent, type KeyboardEvent } from "react";
import { Ellipsis, Loader2, Music2, TriangleAlert } from "lucide-react";
import { plainError } from "../../lib/api";
import { formatLabel } from "../../lib/presets";
import { loadPoster, renameTemplate, startFromTemplate, useTemplates } from "../../lib/templates";
import { formatLength, formatTime } from "../../lib/time";
import type { TemplateInfo } from "../../lib/types";
import { POSTER_CHIP } from "../home/Poster";
import { CARD_BOX } from "../home/ProjectCard";
import { FadeImg } from "../ui";


const shotCount = (t: TemplateInfo) => `${t.shots.length} ${t.shots.length === 1 ? "shot" : "shots"}`;

/** A template with its picture; a click starts a project of it. */
export function TemplateCard({
  template,
  focusable,
  menuOpen,
  onFocus,
  onMenu,
}: {
  template: TemplateInfo;
  /** The one card the grid's Tab stop lands on. */
  focusable: boolean;
  menuOpen: boolean;
  onFocus: (e: FocusEvent) => void;
  onMenu: (at: { x: number; y: number }, keyboard: boolean, back: HTMLElement) => void;
}) {
  const poster = useTemplates((s) => s.posters[template.id]);
  const opening = useTemplates((s) => s.opening === template.id);
  const renaming = useTemplates((s) => s.renaming === template.id);
  const card = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!template.error) loadPoster(template);
  }, [template]);

  const lacks = template.missing.length;
  const shape = formatLabel(template.width, template.height);
  const meta = template.error ? "Can't be opened" : [shape, template.music && `music ${template.music}`].filter(Boolean).join(", ");
  const why = template.error ? plainError(template.error) : template.missing.join("\n");
  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.target !== e.currentTarget) return;
    if (e.key === "Enter" || e.key === " ") {
      e.preventDefault();
      startFromTemplate(template);
    } else if (e.key === "F2" && !template.builtIn && !template.error) {
      e.preventDefault();
      useTemplates.setState({ renaming: template.id });
    } else if (e.key === "ContextMenu" || (e.shiftKey && e.key === "F10")) {
      e.preventDefault();
      e.stopPropagation();
      const r = e.currentTarget.getBoundingClientRect();
      onMenu({ x: r.left + 12, y: r.top + 24 }, true, e.currentTarget);
    }
  };

  return (
    <div
      ref={card}
      role="button"
      data-template={template.id}
      tabIndex={focusable ? 0 : -1}
      aria-busy={opening || undefined}
      aria-label={`${template.name}, ${template.error ? "can't be opened" : `${shotCount(template)}, ${formatLength(template.durationUs)}, ${meta}`}${lacks > 0 ? `, ${template.missing.join(" ")}` : ""}`}
      title={why || `Start a video from “${template.name}”`}
      onClick={() => startFromTemplate(template)}
      onKeyDown={onKeyDown}
      onFocus={onFocus}
      onContextMenu={(e) => {
        e.preventDefault();
        onMenu({ x: e.clientX, y: e.clientY }, false, e.currentTarget);
      }}
      className="group/card relative flex min-w-0 cursor-default flex-col outline-none"
    >
      <div
        className={`relative isolate w-full overflow-hidden rounded-[10px] bg-stage outline-2 transition-[outline-color] duration-[120ms] ease-out after:pointer-events-none after:absolute after:inset-0 after:z-[2] after:rounded-[10px] after:shadow-[inset_0_0_0_1px_rgb(255_255_255/.07)] after:transition-shadow after:duration-[120ms] after:ease-out group-hover/card:after:shadow-[inset_0_0_0_1px_rgb(255_255_255/.35)] ${
          menuOpen ? "outline-offset-2 outline-accent" : "outline-offset-2 outline-transparent group-focus-visible/card:outline-accent"
        }`}
        style={{ aspectRatio: `${CARD_BOX}` }}
      >
        <div className="absolute inset-0 bg-white/[.04]">
          {/* A title sits in the upper half of a tall picture, so the crop keeps more of it than of the bottom. */}
          {poster?.url && <FadeImg src={poster.url} alt="" draggable={false} className="h-full w-full object-cover object-[50%_30%]" />}
        </div>
        {!template.error && (
          <div className="absolute inset-x-2.5 bottom-2.5 z-[1] flex flex-wrap-reverse items-end justify-between gap-1">
            <span className={`tabular ${POSTER_CHIP}`}>{shotCount(template)}</span>
            <span className={`timecode ${POSTER_CHIP} min-w-[50px] justify-center`}>{formatTime(template.durationUs, false)}</span>
          </div>
        )}
        {opening && (
          <span className={`absolute top-1/2 left-1/2 z-[1] -translate-x-1/2 -translate-y-1/2 ${POSTER_CHIP}`}>
            <Loader2 size={11} className="animate-spin" /> Opening…
          </span>
        )}
      </div>
      <div className="mt-2.5 flex min-w-0 items-center gap-2">
        <div className="flex min-w-0 flex-1 flex-col gap-[3px]">
          {renaming ? (
            <RenameField template={template} />
          ) : (
            <div data-name className="truncate text-[14px] leading-[17px] font-semibold text-fg">
              {template.name}
            </div>
          )}
          <div data-meta className={`tabular flex min-w-0 items-center gap-1 text-[12px] leading-[15px] ${template.error ? "text-danger" : "text-muted"}`}>
            {lacks > 0 && <TriangleAlert size={12} className="shrink-0 text-warn" />}
            {lacks > 0 || template.error ? (
              <span className="truncate">{lacks > 1 ? `${lacks} things missing here` : (template.missing[0] ?? meta)}</span>
            ) : (
              <>
                <span className="shrink-0">{shape}</span>
                {template.music && (
                  <>
                    <Music2 size={11} className="ml-1 shrink-0" />
                    <span className="truncate">{template.music}</span>
                  </>
                )}
              </>
            )}
          </div>
        </div>
        <button
          type="button"
          tabIndex={-1}
          aria-hidden
          title="More"
          onClick={(e) => {
            e.stopPropagation();
            const r = e.currentTarget.getBoundingClientRect();
            onMenu({ x: r.left, y: r.bottom + 4 }, false, card.current ?? e.currentTarget);
          }}
          className={`-mr-1 flex h-6 w-6 shrink-0 items-center justify-center rounded-full transition-colors duration-[120ms] ease-out hover:bg-white/[.08] hover:text-fg ${menuOpen ? "bg-white/[.08] text-fg" : "text-muted"}`}
        >
          <Ellipsis size={16} />
        </button>
      </div>
    </div>
  );
}

/** The name as a field: Enter or clicking elsewhere renames, Esc keeps the old name. */
function RenameField({ template }: { template: TemplateInfo }) {
  const [draft, setDraft] = useState(template.name);
  const done = useRef(false);
  const finish = (save: boolean) => {
    if (done.current) return;
    done.current = true;
    useTemplates.setState({ renaming: null });
    if (save) void renameTemplate(template, draft);
    requestAnimationFrame(() => document.querySelector<HTMLElement>(`[data-template="${CSS.escape(template.id)}"]`)?.focus());
  };
  return (
    <input
      autoFocus
      aria-label="Template name"
      value={draft}
      maxLength={80}
      onFocus={(e) => e.currentTarget.select()}
      onChange={(e) => setDraft(e.target.value)}
      onBlur={() => finish(true)}
      onClick={(e) => e.stopPropagation()}
      onKeyDown={(e) => {
        e.stopPropagation();
        if (e.key === "Enter") finish(true);
        if (e.key === "Escape") finish(false);
      }}
      className="h-6 w-full rounded-md border border-accent bg-white/[.055] px-1.5 text-[13px] text-fg outline-none"
    />
  );
}
