import { useLayoutEffect, useRef, useState } from "react";
import { AlertTriangle } from "lucide-react";
import { plainError } from "../../lib/api";
import { GRAPHIC_LOOKS, LARGEST_INPUT, inputLabel, readInput, type GraphicDesign, type GraphicInput } from "../../lib/graphics";
import { editClip } from "../../lib/store";
import type { GraphicValue } from "../../lib/types";
import { ColorInput, NumberInput, Section, Segmented, useLockReason } from "../ui";
import { GetPersonModel, usePersonModel } from "./BackgroundSection";
import { FieldRow } from "./TextSection";

const TALLEST_FIELD = 104;

type Save = (name: string, value: GraphicValue) => Promise<unknown>;

function TextInput({ input, save }: { input: Extract<GraphicInput, { kind: "text" }>; save: Save }) {
  const lock = useLockReason();
  const [draft, setDraft] = useState<string | null>(null);
  const field = useRef<HTMLTextAreaElement>(null);
  const cancel = useRef(false);
  const shown = draft ?? input.value;
  useLayoutEffect(() => {
    const el = field.current;
    if (!el) return;
    el.style.height = "auto";
    el.style.height = `${Math.min(el.scrollHeight + 2, TALLEST_FIELD)}px`;
  }, [shown]);
  const label = inputLabel(input.name);
  return (
    <FieldRow label={label}>
      <textarea
        ref={field}
        aria-label={label}
        rows={1}
        disabled={!!lock}
        title={lock ?? undefined}
        value={shown}
        onChange={(e) => setDraft(e.target.value)}
        onKeyDown={(e) => {
          if (e.nativeEvent.isComposing) return;
          if (e.key === "Enter" && !e.shiftKey) {
            e.preventDefault();
            e.currentTarget.blur();
          } else if (e.key === "Escape") {
            e.stopPropagation();
            cancel.current = true;
            e.currentTarget.blur();
          }
        }}
        onBlur={() => {
          const typed = draft;
          const keep = !cancel.current && typed !== null && typed !== input.value;
          cancel.current = false;
          if (!keep) return setDraft(null);
          const showSavedValue = () => setDraft((d) => (d === typed && document.activeElement !== field.current ? null : d));
          void save(input.name, typed).then(showSavedValue);
        }}
        className={`scroll-shown w-full resize-none rounded-lg border px-2.5 py-[6px] text-[13px] leading-[18px] outline-offset-0 focus:border-accent ${lock ? "border-transparent bg-transparent text-fg/80" : "border-white/[.08] bg-white/[.055] text-fg"}`}
      />
    </FieldRow>
  );
}

function NumberRow({ input, save }: { input: Extract<GraphicInput, { kind: "number" }>; save: Save }) {
  const lock = useLockReason();
  const label = inputLabel(input.name);
  const format = (v: number) => v.toFixed(input.decimals);
  return (
    <div className="flex min-h-7 items-center gap-2" title={lock ?? undefined}>
      <span className="min-w-0 flex-1 truncate text-[12px] leading-4 text-muted">{label}</span>
      <NumberInput label={label} value={input.value} min={-LARGEST_INPUT} max={LARGEST_INPUT} step={10 ** -input.decimals} format={format} parse={(typed) => readInput(typed, input.decimals)} onChange={(v) => void save(input.name, v)} className="w-24" />
    </div>
  );
}

/** What the person standing in the graphic's 3D scene still needs before they show as they will be exported. */
export function PersonNeeds() {
  const models = usePersonModel("person");
  if (!models || models.downloaded) return null;
  if (!models.unavailable)
    return (
      <div className="px-4 pb-3">
        <GetPersonModel models={models} what="the person models" set="person" />
      </div>
    );
  return (
    <p role="status" className="flex items-start gap-1.5 px-4 pb-3 text-[12px] text-muted">
      <AlertTriangle size={14} className="mt-px shrink-0 text-warn" />
      {plainError(models.unavailable)}
    </p>
  );
}

/** The look and colours of a graphic Nuzky designed: a change designs it again with the same words. */
function DesignSection({ clipId, design }: { clipId: string; design: GraphicDesign }) {
  const change = (field: keyof GraphicDesign, value: string) =>
    void editClip(clipId, (c) => (c.content.type === "graphic" ? { type: "updateGraphic", clipId: c.id, scene: { [field]: value } } : null), `${clipId}:design:${field}`);
  return (
    <Section title="Look">
      <Segmented compact label="Look" options={GRAPHIC_LOOKS.map(({ id, label }) => ({ id: id as string, label }))} value={design.look} onChange={(look) => change("look", look)} />
      <ColorInput label="Color" value={design.color} onChange={(color) => change("color", color)} />
      <ColorInput label="Accent" value={design.accent} onChange={(accent) => change("accent", accent)} />
    </Section>
  );
}

/** What a graphic lets the user change: its words and numbers, each saved as one step, and its look. */
export function GraphicSection({ clipId, inputs, design }: { clipId: string; inputs: GraphicInput[]; design: GraphicDesign | null }) {
  const save: Save = (name, value) =>
    editClip(clipId, (c) => (c.content.type === "graphic" ? { type: "updateGraphic", clipId: c.id, values: { [name]: value } } : null), `${clipId}:input:${name}`);
  return (
    <>
      {inputs.length > 0 && (
        <Section>
          {inputs.map((input) => (input.kind === "text" ? <TextInput key={input.name} input={input} save={save} /> : <NumberRow key={input.name} input={input} save={save} />))}
        </Section>
      )}
      {design && <DesignSection clipId={clipId} design={design} />}
    </>
  );
}
