import { useState } from "react";
import { useEditor } from "../../lib/store";

/** The look of the text the creator writes, to say or to have read. */
export const SCRIPT =
  "scroll-shown min-h-0 flex-1 resize-none rounded-lg border border-white/[.08] bg-white/[.055] px-3 py-2.5 text-[15px] leading-[22px] text-fg placeholder:text-muted focus:border-accent disabled:opacity-40";

/**
 * The project's script. While it has focus the field shows what was typed, not the confirmed project, which
 * arrives a moment later and would move the caret; each focus is one undo step.
 */
export function ScriptField({ disabled, label = "Script", placeholder = "Paste or write what you'll say" }: { disabled: string | null; label?: string; placeholder?: string }) {
  const script = useEditor((s) => s.snap?.project.script ?? "");
  const edit = useEditor((s) => s.edit);
  const [draft, setDraft] = useState<string | null>(null);
  return (
    <>
      <label htmlFor="voiceover-script" className="mt-4 mb-1.5 text-[12px] leading-4 text-muted">
        {label}
      </label>
      <textarea
        id="voiceover-script"
        data-voiceover-script
        value={draft ?? script}
        disabled={!!disabled}
        title={disabled ?? undefined}
        placeholder={placeholder}
        spellCheck
        onChange={(e) => {
          setDraft(e.target.value);
          void edit({ type: "setScript", text: e.target.value }, "script");
        }}
        onBlur={() => setDraft(null)}
        className={SCRIPT}
      />
    </>
  );
}
