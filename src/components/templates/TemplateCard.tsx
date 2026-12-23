import { useEffect, useRef, useState, type FocusEvent, type KeyboardEvent } from "react";
import { Ellipsis, Loader2, Music2, TriangleAlert } from "lucide-react";
import { plainError } from "../../lib/api";
import { formatLabel } from "../../lib/presets";
import { loadPoster, renameTemplate, startFromTemplate, useTemplates } from "../../lib/templates";
import { formatLength } from "../../lib/time";
import type { TemplateInfo } from "../../lib/types";
import { FadeImg } from "../ui";

/** Width over height of a card's picture box, as a project card's. */
const CARD_BOX = 4 / 5;
const chip = "tabular rounded-[5px] bg-black/60 px-1.5 py-[3px] text-[11px] font-medium leading-none text-fg";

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
  const ratio = template.width / Math.max(1, template.height);
  const frame = ratio < CARD_BOX ? { height: "100%", aspectRatio: `${ratio}` } : { width: "100%", aspectRatio: `${ratio}` };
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
        className={`relative flex w-full items-center justify-center overflow-hidden rounded-[10px] bg-stage outline transition-[outline-color] duration-[120ms] ease-out ${
          menuOpen
            ? "outline-2 outline-offset-2 outline-accent"
            : "outline-1 -outline-offset-1 outline-white/[.06] group-hover/card:outline-white/[.16] group-focus-visible/card:outline-2 group-focus-visible/card:outline-offset-2 group-focus-visible/card:outline-accent"
        }`}
        style={{ aspectRatio: `${CARD_BOX}` }}
      >
        <div className="relative overflow-hidden bg-white/[.04]" style={frame}>
          {poster?.url && <FadeImg src={poster.url} alt="" draggable={false} className="h-full w-full object-cover" />}
          {!template.error && (
            <>
              <span className={`absolute bottom-1.5 left-1.5 ${chip}`}>{shotCount(template)}</span>
              <span className={`absolute bottom-1.5 right-1.5 ${chip}`}>{formatLength(template.durationUs)}</span>
            </>
          )}
        </div>
        {opening && (
          <span className={`absolute left-1/2 top-1/2 flex -translate-x-1/2 -translate-y-1/2 items-center gap-1 whitespace-nowrap ${chip}`}>
            <Loader2 size={11} className="animate-spin" /> Opening…
          </span>
        )}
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
          className={`absolute right-1.5 top-1.5 flex h-6 w-6 items-center justify-center rounded-full bg-black/55 text-fg transition-opacity duration-[120ms] hover:bg-black/75 group-hover/card:opacity-100 group-focus-visible/card:opacity-100 ${menuOpen ? "opacity-100" : "opacity-0"}`}
        >
          <Ellipsis size={14} />
        </button>
      </div>
      {renaming ? (
        <RenameField template={template} />
      ) : (
        <div data-name className="mt-2 truncate text-[13px] font-medium text-fg">
          {template.name}
        </div>
      )}
      <div data-meta className={`tabular mt-0.5 flex min-w-0 items-center gap-1 text-[12px] ${template.error ? "text-danger" : "text-muted"}`}>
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
      className="mt-1.5 h-6 w-full rounded-md border border-accent bg-white/[.055] px-1.5 text-[13px] text-fg outline-none"
    />
  );
}
