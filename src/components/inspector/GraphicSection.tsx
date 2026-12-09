import { useLayoutEffect, useRef, useState } from "react";
import type { GraphicInput } from "../../lib/graphics";
import { editClip } from "../../lib/store";
import type { GraphicValue } from "../../lib/types";
import { NumberInput, Section, useLockReason } from "../ui";
import { FieldRow } from "./TextSection";

const ENGINE_LARGEST_NUMBER = 1e15 - 1;
const TALLEST_FIELD = 104;

const labelOf = (name: string) => name.charAt(0).toUpperCase() + name.slice(1);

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
  const label = labelOf(input.name);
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
        className="scroll-shown w-full resize-none rounded-lg border border-white/[.08] bg-white/[.055] px-2.5 py-[6px] text-[13px] leading-[18px] text-fg outline-offset-0 focus:border-accent disabled:opacity-40"
      />
    </FieldRow>
  );
}

function NumberRow({ input, save }: { input: Extract<GraphicInput, { kind: "number" }>; save: Save }) {
  const lock = useLockReason();
  const label = labelOf(input.name);
  const format = (v: number) => v.toFixed(input.decimals);
  return (
    <div className="flex min-h-7 items-center gap-2" title={lock ?? undefined}>
      <span className="min-w-0 flex-1 truncate text-[12px] leading-4 text-muted">{label}</span>
      <NumberInput label={label} value={input.value} min={-ENGINE_LARGEST_NUMBER} max={ENGINE_LARGEST_NUMBER} step={10 ** -input.decimals} format={format} onChange={(v) => void save(input.name, v)} className="h-7 w-28" />
    </div>
  );
}

/** The words and numbers a graphic's scene lets the user change, each saved as one step. */
export function GraphicSection({ clipId, inputs }: { clipId: string; inputs: GraphicInput[] }) {
  const save: Save = (name, value) =>
    editClip(clipId, (c) => (c.content.type === "graphic" ? { type: "updateGraphic", clipId: c.id, values: { [name]: value } } : null), `${clipId}:input:${name}`);
  return (
    <Section>
      {inputs.map((input) => (input.kind === "text" ? <TextInput key={input.name} input={input} save={save} /> : <NumberRow key={input.name} input={input} save={save} />))}
    </Section>
  );
}
