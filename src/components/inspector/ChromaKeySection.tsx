import { AlertTriangle, Pipette } from "lucide-react";
import { hasHue, keyOf, type ScreenKey, setKey, startPickingScreen, stopPickingScreen, turnOff, turnOn, useKey } from "../../lib/chromaKey";
import type { Clip } from "../../lib/types";
import { ColorInput, IconButton, Section, Slider, Switch } from "../ui";
import { useFold } from "./folds";

const AMOUNTS = [
  { key: "strength", label: "Strength", title: "More clears shadows and folds of the screen, less keeps clothes and hair near its color" },
  { key: "softness", label: "Softness", title: "How gradually the edge fades" },
  { key: "spill", label: "Spill", title: "How much of the screen's light comes off hair, skin and clothes" },
] as const;

/**
 * Takes a green or blue screen out of one or more video and image clips, so the tracks below show through. Turned on,
 * it finds the screen's colour itself; the eyedropper picks it from the preview. `fold`: the section folds, as in a
 * clip's Video tab.
 */
export function ChromaKeySection({ clips, fold = false }: { clips: Clip[]; fold?: boolean }) {
  const ids = clips.map((c) => c.id);
  const finding = useKey((s) => ids.some((id) => s.finding.includes(id)));
  const notFound = useKey((s) => ids.some((id) => s.notFound.includes(id)));
  const picking = useKey((s) => !!s.picking && s.picking.ids.some((id) => ids.includes(id)));
  const keys = clips.map(keyOf);
  const found = keys.filter((k) => k !== null);
  const first: ScreenKey | undefined = found[0];
  const on = found.length === clips.length;
  const same = (value: (k: ScreenKey) => string | number) => on && found.every((k) => value(k) === value(first));
  const gray = found.some((k) => !hasHue(k.color));
  const problem = notFound ? "no screen found" : gray ? "nothing removed" : null;
  const said = finding ? "Finding the screen" : on ? "On" : first ? "Mixed" : "Off";
  const folding = useFold("key", [said, problem].filter(Boolean).join(" · "), !!first);
  const batch = ids.join(",");

  return (
    <Section title="Chroma key" fold={fold ? folding : undefined}>
      <div className="flex items-center justify-between gap-2">
        <span className="text-[12px] text-muted">Remove the green or blue screen</span>
        <Switch label="Chroma key" checked={on || finding} onChange={(v) => void (v ? turnOn(clips) : turnOff(ids))} />
      </div>
      {finding && (
        <p role="status" className="text-[12px] text-muted">
          Finding the screen's color…
        </p>
      )}
      {first && !finding && (
        <>
          <div className="flex items-center gap-1">
            <div className="min-w-0 flex-1">
              <ColorInput label="Screen color" value={first.color} mixed={!same((k) => k.color)} onChange={(color) => void setKey(ids, { color }, `${batch}:key-color`)} />
            </div>
            <IconButton
              label={picking ? "Cancel picking the screen's color" : "Pick the screen's color in the preview"}
              active={picking}
              data-pick-screen
              onClick={() => (picking ? stopPickingScreen() : startPickingScreen(ids))}
            >
              <Pipette size={15} />
            </IconButton>
          </div>
          {(notFound || gray) && (
            <p role="status" className="flex items-start gap-1.5 text-[12px] text-muted">
              <AlertTriangle size={14} className="mt-px shrink-0 text-warn" />
              {notFound ? "No green or blue screen was found. Pick its color in the preview." : "Gray, black and white can't be removed. Pick the color of the screen."}
            </p>
          )}
          {AMOUNTS.map(({ key, label, title }) => (
            <Slider
              key={key}
              label={label}
              title={title}
              mixed={!same((k) => k[key])}
              value={first[key] * 100}
              min={0}
              max={100}
              step={1}
              unit="%"
              format={(v) => String(Math.round(v))}
              onChange={(v) => void setKey(ids, { [key]: v / 100 }, `${batch}:key-${key}`)}
            />
          ))}
        </>
      )}
    </Section>
  );
}
