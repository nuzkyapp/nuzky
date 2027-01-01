import { useEffect, useRef, useState } from "react";
import { CircleMinus, TriangleAlert, X } from "lucide-react";
import { api, errorText, plainError } from "../../lib/api";
import { useEditor } from "../../lib/store";
import { freeTemplateName } from "../../lib/templateNames";
import { saveTemplate, useTemplates } from "../../lib/templates";
import { clock, formatDuration } from "../../lib/time";
import type { PlannedClip, TemplatePlan } from "../../lib/types";
import { Button, Checkbox, FadeImg, IconButton, Notice, trapTab } from "../ui";

const close = () => useTemplates.setState({ saving: null });

/** Save as template: its name, which clips become empty shots, and what stays or goes. */
export function SaveTemplateDialog() {
  const saving = useTemplates((s) => s.saving);
  return saving && <Dialog key={saving.path} path={saving.path} suggested={saving.name} />;
}

function Dialog({ path, suggested }: { path: string; suggested: string }) {
  const dialog = useRef<HTMLDivElement>(null);
  const list = useTemplates((s) => s.list);
  // Saving a video made from a template must not replace it by default; its name typed here does, and says so.
  const [typed, setName] = useState<string | null>(null);
  const name = typed ?? freeTemplateName(suggested, list);
  const [plan, setPlan] = useState<TemplatePlan | null>(null);
  const [empty, setEmpty] = useState<Set<number>>(new Set());
  /** What belongs in each shot, by its place in the plan. */
  const [names, setNames] = useState<Record<number, string>>({});
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const taken = list?.some((t) => !t.builtIn && t.name.toLowerCase() === name.trim().toLowerCase()) ?? false;

  useEffect(() => {
    const opener = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    dialog.current?.querySelector("input")?.focus();
    return () => opener?.focus();
  }, []);
  useEffect(() => {
    let live = true;
    api.templatePlan(path).then(
      (read) => {
        if (!live) return;
        setPlan(read);
        setEmpty(new Set(read.clips.flatMap((c, i) => (c.empty ? [i] : []))));
        setNames(Object.fromEntries(read.clips.flatMap((c, i) => (c.shotName ? [[i, c.shotName]] : []))));
      },
      (e) => live && setError(plainError(errorText(e))),
    );
    return () => {
      live = false;
    };
  }, [path]);

  const toggle = (i: number, on: boolean) => {
    const next = new Set(empty);
    if (on) next.add(i);
    else next.delete(i);
    setEmpty(next);
  };
  const reason = !name.trim() ? "Give the template a name" : !plan ? "Reading the project" : plan.clips.length === 0 ? "The project has no video or picture" : empty.size === 0 ? "Check at least one shot, so there is a place for new footage" : null;
  const save = async () => {
    if (reason || busy || !plan) return;
    setBusy(true);
    setError(null);
    const shots = plan.clips.flatMap((c, i) => (empty.has(i) ? [{ clipId: c.clipIds[0], name: names[i]?.trim() || null }] : []));
    const why = await saveTemplate(name, shots, taken);
    setBusy(false);
    if (why) setError(why);
  };

  return (
    <div data-exit className="scrim-in fixed inset-0 z-[100] flex items-center justify-center bg-black/55" onPointerDown={(e) => e.target === e.currentTarget && close()}>
      <div
        ref={dialog}
        role="dialog"
        aria-modal="true"
        aria-labelledby="save-template-title"
        onKeyDown={(e) => {
          trapTab(e);
          e.stopPropagation();
          if (e.key === "Escape") {
            e.preventDefault();
            close();
          }
        }}
        className="overlay overlay-solid dialog-in flex max-h-[calc(100vh-48px)] w-[520px] max-w-[calc(100vw-48px)] flex-col rounded-[20px] p-6"
      >
        <div className="mb-4 flex shrink-0 items-start justify-between gap-3">
          <h2 id="save-template-title" className="text-[17px] font-semibold leading-[22px] tracking-[-0.025em]">
            Save as a template
          </h2>
          <IconButton label="Close" round className="-mr-2 -mt-1" onClick={close}>
            <X size={16} />
          </IconButton>
        </div>
        <label className="flex shrink-0 flex-col gap-1.5">
          <span className="text-[12px] text-muted">Name</span>
          <input
            value={name}
            maxLength={80}
            onFocus={(e) => e.currentTarget.select()}
            onChange={(e) => setName(e.target.value)}
            onKeyDown={(e) => e.key === "Enter" && void save()}
            className="h-8 rounded-lg border border-white/[.08] bg-white/[.055] px-2.5 text-[13px] text-fg outline-none focus:border-accent"
          />
        </label>
        {taken && (
          <p className="mt-1.5 flex shrink-0 items-center gap-1.5 text-[12px] text-fg" role="status">
            <TriangleAlert size={13} className="shrink-0 text-warn" /> This replaces your template “{name.trim()}”.
          </p>
        )}
        <div className="mt-5 flex shrink-0 items-baseline justify-between gap-3">
          <h3 className="text-[13px] font-semibold text-fg">New footage each time</h3>
          {plan && plan.clips.length > 0 && <span className="tabular text-[12px] text-muted">{`${empty.size} of ${plan.clips.length}`}</span>}
        </div>
        <p className="mt-0.5 shrink-0 text-[12px] text-muted">Checked shots are left empty. Name what to film for each.</p>
        <div className="scroll-shown -mx-2 mt-2 min-h-[88px] flex-1 overflow-y-auto">
          {!plan && !error && [0, 1, 2].map((i) => <div key={i} className="skeleton mx-2 mb-1 h-11 rounded-lg" />)}
          {plan?.clips.map((clip, i) => (
            <ClipRow
              key={clip.clipIds[0]}
              clip={clip}
              checked={empty.has(i)}
              onChange={(on) => toggle(i, on)}
              name={names[i] ?? ""}
              unnamed={`Shot ${[...empty].filter((j) => j < i).length + 1}`}
              onName={(text) => setNames((now) => ({ ...now, [i]: text }))}
            />
          ))}
        </div>
        {plan && (plan.stays.length > 0 || plan.leftOut.length > 0) && (
          <div className="mt-4 flex shrink-0 flex-col gap-1.5 text-[12px]">
            {plan.stays.length > 0 && (
              <p className="text-fg">
                <span className="text-muted">Stays: </span>
                {plan.stays.join(", ")}
              </p>
            )}
            {plan.leftOut.map((line) => (
              <p key={line} className="flex items-start gap-1.5 text-muted">
                <CircleMinus size={14} className="mt-px shrink-0" />
                {`Left out: ${line[0].toLowerCase()}${line.slice(1)}`}
              </p>
            ))}
          </div>
        )}
        {error && (
          <div className="mt-4 shrink-0">
            <Notice kind="warn">{error}</Notice>
          </div>
        )}
        <div className="mt-5 flex shrink-0 items-center justify-end gap-2">
          <Button pill onClick={close}>
            Cancel
          </Button>
          <Button pill variant="primary" disabled={!!reason || busy} disabledReason={reason ?? "Saving the template"} onClick={() => void save()}>
            {busy ? "Saving…" : taken ? "Replace template" : "Save template"}
          </Button>
        </div>
      </div>
    </div>
  );
}

function ClipRow({ clip, checked, onChange, name, unnamed, onName }: { clip: PlannedClip; checked: boolean; onChange: (on: boolean) => void; name: string; unnamed: string; onName: (text: string) => void }) {
  // The open project has thumbnails of its media; another one shows its names alone.
  const thumb = useEditor((s) => s.thumbs[clip.assetId]);
  const when = `${formatDuration(clip.durationUs)} at ${clock(clip.startUs)}`;
  return (
    <div className="flex min-h-12 items-center gap-3 px-2 py-1">
      <Checkbox label={`${clip.name}, ${when}, is new each time`} hideLabel checked={checked} onChange={onChange} />
      {thumb && (
        <span className="h-9 w-9 shrink-0 overflow-hidden rounded-md bg-stage">
          <FadeImg src={thumb} alt="" draggable={false} className="h-full w-full object-cover" />
        </span>
      )}
      <span className="flex min-w-0 flex-1 flex-col">
        {checked ? (
          <input
            aria-label={`What belongs in the shot of ${clip.name}`}
            placeholder={unnamed}
            value={name}
            maxLength={80}
            onChange={(e) => onName(e.target.value)}
            className="h-6 rounded-md border border-white/[.08] bg-transparent px-1.5 text-[13px] text-fg outline-none placeholder:text-muted hover:border-white/15 focus:border-accent focus:bg-white/[.055]"
          />
        ) : (
          <span className="flex h-6 items-center text-[13px] text-fg">Stays in the template</span>
        )}
        <span className="tabular flex min-w-0 gap-1 text-[11px] text-muted">
          <span className="truncate">{clip.name}</span>
          <span className="shrink-0">· {when}</span>
        </span>
      </span>
    </div>
  );
}
