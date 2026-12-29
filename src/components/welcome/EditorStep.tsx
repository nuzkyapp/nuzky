import { useEffect, useMemo, useState } from "react";
import { bringOverDrafts, findDrafts, projectOf, useCapCut } from "../../lib/capcut";
import { PRESETS, choosePreset, useKeys, type PresetId } from "../../lib/keys";
import { useLibrary } from "../../lib/library";
import { Big, BigSwitch, Caps, Question, answerKeys, chosenRow, idleRow } from "./parts";
import type { StepProps } from "./Welcome";

const EDITORS: { id: PresetId; name: string }[] = [
  { id: "capcut", name: PRESETS.capcut.name },
  { id: "premiere", name: PRESETS.premiere.name },
  { id: "resolve", name: PRESETS.resolve.name },
  { id: "finalCut", name: PRESETS.finalCut.name },
  { id: "nuzky", name: "None, this is my first" },
];
const COLUMNS = [
  { id: "split", name: "Split" },
  { id: "deleteLeft", name: "Trim left" },
  { id: "deleteRight", name: "Trim right" },
] as const;

/** Which editor the person comes from. Continue puts another set of keys in place; the set they have already stays with every key they changed. */
export function EditorStep({ l, next, back }: StepProps) {
  const { preset, changed } = useKeys();
  const [picked, setPicked] = useState(preset);
  const drafts = useCapCut((s) => s.drafts);
  const projects = useLibrary((s) => s.projects);
  const fresh = useMemo(() => (drafts ?? []).filter((d) => !projectOf(projects, d)), [drafts, projects]);
  const [bring, setBring] = useState(false);
  useEffect(() => void findDrafts(), []);
  const dropped = Object.keys(changed).length;
  const replaces = picked !== preset && dropped > 0;

  const go = () => {
    if (picked !== preset) choosePreset(picked);
    if (bring && fresh.length) void bringOverDrafts(fresh);
    next();
  };
  return (
    <>
      <Question title="Which editor do your hands know?" compact={l.compact} width={460}>
        Nuzky takes over its shortcuts. You can change any key next.
      </Question>
      <div role="radiogroup" aria-labelledby="welcome-question" onKeyDown={answerKeys} className="flex flex-col gap-0.5">
        <div data-in aria-hidden className={`flex justify-end px-4 text-[12px] leading-[15px] text-muted ${l.compact ? "pb-1.5" : "pb-2"}`}>
          {COLUMNS.map(({ id, name }) => (
            <span key={id} className="w-[76px] text-center whitespace-nowrap">
              {name}
            </span>
          ))}
        </div>
        {EDITORS.map(({ id, name }) => {
          const on = id === picked;
          return (
            <button
              key={id}
              type="button"
              role="radio"
              aria-checked={on}
              tabIndex={on ? 0 : -1}
              data-in
              data-editor={id}
              onClick={() => setPicked(id)}
              onFocus={(e) => e.currentTarget.matches(":focus-visible") && setPicked(id)}
              className={`flex w-full items-center rounded-[12px] px-4 text-left ${l.compact ? "h-11" : "h-[54px]"} ${on ? chosenRow : idleRow}`}
            >
              <span className={`min-w-0 flex-1 truncate font-semibold tracking-[-.4px] ${l.compact ? "text-[18px]" : "text-[20px]"} ${on ? "text-white" : "text-[#c9c9cf]"}`}>{name}</span>
              {COLUMNS.map(({ id: action, name: label }) => (
                <span key={action} aria-label={label} className="flex w-[76px] justify-center">
                  <Caps chord={PRESETS[id].keys[action][0]} dim={!on} />
                </span>
              ))}
            </button>
          );
        })}
      </div>
      {replaces && (
        <p role="status" className="-mt-3 text-[13px] text-warn">
          Continue replaces {dropped === 1 ? "the 1 key you changed" : `the ${dropped} keys you changed`}.
        </p>
      )}
      {fresh.length > 0 && (
        <div data-in data-drafts className={`flex items-center gap-3.5 rounded-[12px] bg-white/[.05] px-4 ${l.compact ? "py-2.5" : "py-3.5"}`}>
          <div className="flex min-w-0 flex-1 flex-col gap-[3px]">
            <span className="text-[14px] leading-[17px] font-semibold text-fg">Bring over {fresh.length === 1 ? "1 CapCut draft" : `${fresh.length} CapCut drafts`}</span>
            <span id="welcome-drafts" className="text-[13px] leading-4 text-muted">
              Copies them. CapCut keeps its own.
            </span>
          </div>
          <BigSwitch label="Bring over CapCut drafts" checked={bring} onChange={setBring} describedBy="welcome-drafts" />
        </div>
      )}
      <div data-in className="flex gap-2.5">
        <Big variant="primary" data-continue onClick={go}>
          Continue
        </Big>
        <Big onClick={back}>Back</Big>
      </div>
    </>
  );
}
