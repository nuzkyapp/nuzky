import { useEffect } from "react";
import { AlertTriangle, Check, Minus, Play, Square } from "lucide-react";
import { usePreview } from "../../lib/preview";
import { EQUALIZERS, EQUALIZER_DB, ROOMS, VOICES, cutTailUs, equalizerOf, hasChoice, lastShot, roomOf, sameBands, voiceOf, type Choice } from "../../lib/soundChoices";
import { choose, listen, silence, stopListening, useListening } from "../../lib/soundEffects";
import { editClips, useEditor } from "../../lib/store";
import type { Clip, Equalizer } from "../../lib/types";
import { Button, Section, Slider, gridKeys, lockedProps, useLockReason } from "../ui";
import { useFold } from "./folds";

const percent = (v: number) => `${Math.round(v * 100)} %`;
const db = (v: number) => `${v < 0 ? "−" : v > 0 ? "+" : ""}${Math.abs(Math.round(v))}`;

const isNone = (choice: Choice) => choice.id === "none" || choice.id === "flat";

/** One choice: its name gives it to the clips, the button before it plays them with it first. */
function ChoiceCell({ clips, choice, label, title }: { clips: Clip[]; choice: Choice; label: string; title?: string }) {
  const lock = useLockReason();
  const playing = useListening((s) => s.now?.choice.group === choice.group && s.now.choice.id === choice.id);
  const having = clips.filter((c) => hasChoice(c, choice)).length;
  const chosen = having === clips.length;
  const some = having > 0 && !chosen;
  const ids = clips.map((c) => c.id);
  const listenTo = isNone(choice) ? "Listen without it" : `Listen to ${label} first`;
  return (
    <div className={`flex h-8 min-w-0 items-center rounded-md bg-white/[.06] ${chosen ? "bg-accent/[.18]! shadow-[inset_0_0_0_1px_rgb(41_151_255/.5)]" : ""} ${lock ? "opacity-40" : ""}`}>
      <button
        type="button"
        data-listen={choice.id}
        aria-label={playing ? "Stop" : listenTo}
        title={playing ? "Stop" : listenTo}
        onClick={() => void listen(ids, choice)}
        {...lockedProps(lock)}
        className={`flex h-8 w-7 shrink-0 items-center justify-center rounded-md transition-colors duration-[120ms] ease-out -outline-offset-2 aria-disabled:cursor-not-allowed ${playing ? "text-accent" : "text-muted"} ${lock ? "" : "hover:bg-white/[.12] hover:text-fg"}`}
      >
        {playing ? <Square size={11} fill="currentColor" /> : <Play size={12} fill="currentColor" />}
      </button>
      <button
        type="button"
        data-choice={choice.id}
        aria-pressed={some ? "mixed" : chosen}
        title={[isNone(choice) ? "Use none" : `Use ${label}`, title].filter(Boolean).join(". ")}
        onClick={() => void choose(ids, choice)}
        {...lockedProps(lock)}
        className={`flex h-8 min-w-0 flex-1 items-center gap-1 rounded-md pr-2 pl-1.5 text-left text-[12px] text-fg transition-colors duration-[120ms] ease-out -outline-offset-2 aria-disabled:cursor-not-allowed ${lock ? "" : "hover:bg-white/[.07]"}`}
      >
        <span className="min-w-0 flex-1 truncate">{label}</span>
        {chosen && <Check size={13} className="shrink-0 text-accent" />}
        {some && <Minus size={13} className="shrink-0 text-accent" />}
      </button>
    </div>
  );
}

const tile = (button: HTMLElement) => button.parentElement ?? button;
const nameKeys = gridKeys("[data-choice]", tile);
const listenKeys = gridKeys("[data-listen]", tile);

function Choices({ label, clips, group, options }: { label: string; clips: Clip[]; group: Choice["group"]; options: { id: string; label: string; title?: string }[] }) {
  const project = useEditor((s) => s.snap!.project);
  const listening = useListening((s) => s.now?.choice.group === group);
  const muted = usePreview((s) => s.muted);
  useEffect(
    () => () => {
      if (useListening.getState().now?.choice.group === group) stopListening();
    },
    [group],
  );
  const why = listening ? silence(project, clips, muted) : null;
  return (
    <>
      <div
        role="group"
        aria-label={label}
        onKeyDown={(e) => {
          nameKeys(e);
          if (!e.defaultPrevented) listenKeys(e);
        }}
        className="grid grid-cols-2 gap-1.5"
      >
        {options.map((o) => (
          <ChoiceCell key={o.id} clips={clips} choice={{ group, id: o.id } as Choice} label={o.label} title={o.title} />
        ))}
      </div>
      {why && (
        <p role="status" className="flex items-start gap-1.5 text-[12px] text-muted">
          <AlertTriangle size={14} className="mt-px shrink-0 text-warn" />
          {why}
        </p>
      )}
    </>
  );
}

/** What plays, at the right of its section's title, so nothing below moves when it starts. */
function NowPlaying({ group, options }: { group: Choice["group"]; options: { id: string; label: string }[] }) {
  const id = useListening((s) => (s.now?.choice.group === group ? s.now.choice.id : null));
  return (
    <span role="status" className="text-[12px] text-muted">
      {id !== null && `Playing ${id === "none" || id === "flat" ? "without it" : options.find((o) => o.id === id)?.label}`}
    </span>
  );
}

const said = <T,>(values: T[], name: (v: T) => string) => (values.every((v) => name(v) === name(values[0])) ? name(values[0]) : "Mixed");

/**
 * What a clip's sound is changed into on purpose: the voice changer, the equalizer and the room, in the order the sound
 * goes through them. They need no preparation, so a change is heard at once, also while the video plays.
 */
export function SoundEffectSections({ clips, coalesce }: { clips: Clip[]; coalesce: string }) {
  const project = useEditor((s) => s.snap!.project);
  const lock = useLockReason();
  const ids = clips.map((c) => c.id);
  const shown = ids.join();
  useEffect(() => () => stopListening(), [shown]);

  const voices = clips.map(voiceOf);
  const rooms = clips.map(roomOf);
  const bands = clips.map(equalizerOf);
  const voiced = voices.every((v) => v.kind !== "none");
  const roomy = rooms.every((r) => r.kind !== "none");
  const equalized = (b: Equalizer) => {
    const preset = EQUALIZERS.find((e) => sameBands(e.bands, b));
    return preset?.label ?? `${db(b.bassDb)} ${db(b.midDb)} ${db(b.trebleDb)} dB`;
  };
  const voiceFold = useFold("voiceEffect", said(voices, (v) => (v.kind === "none" ? "None" : `${VOICES.find((o) => o.id === v.kind)?.label} ${percent(v.strength)}`)), voices.some((v) => v.kind !== "none"));
  const equalizerFold = useFold("equalizer", said(bands, equalized), bands.some((b) => !sameBands(b, EQUALIZERS[0].bands)));
  const roomFold = useFold("room", said(rooms, (r) => (r.kind === "none" ? "None" : `${ROOMS.find((o) => o.id === r.kind)?.label} ${percent(r.strength)}`)), rooms.some((r) => r.kind !== "none"));

  const band = (key: keyof Equalizer, label: string) => (
    <Slider
      label={label}
      name={`${label} level`}
      mixed={bands.some((b) => b[key] !== bands[0][key])}
      value={bands[0][key]}
      min={-EQUALIZER_DB}
      max={EQUALIZER_DB}
      step={1}
      neutral={0}
      unit="dB"
      format={(v) => String(Math.round(v))}
      onChange={(v) => editClips(ids, (c) => ({ type: "updateClip", clipId: c.id, equalizer: { ...equalizerOf(c), [key]: v } }), `${coalesce}:equalizer:${key}`)}
    />
  );
  const lostUs = cutTailUs(project, clips);
  const shot = lostUs > 0 ? lastShot(project) : null;
  const lost = (lostUs / 1e6).toFixed(1);

  return (
    <>
      <Section title="Voice changer" fold={voiceFold} actions={<NowPlaying group="voice" options={VOICES} />}>
        <Choices label="Voice changer" clips={clips} group="voice" options={VOICES} />
        {voiced && (
          <Slider
            label="Strength"
            name="Voice changer strength"
            mixed={voices.some((v) => v.strength !== voices[0].strength)}
            value={voices[0].strength * 100}
            min={1}
            max={100}
            step={1}
            unit="%"
            format={(v) => String(Math.round(v))}
            onChange={(v) => editClips(ids, (c) => (voiceOf(c).kind === "none" ? null : { type: "updateClip", clipId: c.id, voiceEffect: { ...voiceOf(c), strength: v / 100 } }), `${coalesce}:voiceEffect`)}
          />
        )}
      </Section>
      <Section title="Equalizer" fold={equalizerFold} actions={<NowPlaying group="equalizer" options={EQUALIZERS} />}>
        <Choices label="Equalizer presets" clips={clips} group="equalizer" options={EQUALIZERS} />
        {band("bassDb", "Bass")}
        {band("midDb", "Mid")}
        {band("trebleDb", "Treble")}
      </Section>
      <Section title="Echo and rooms" fold={roomFold} actions={<NowPlaying group="room" options={ROOMS} />}>
        <Choices label="Echo and rooms" clips={clips} group="room" options={ROOMS} />
        {roomy && (
          <Slider
            label="Strength"
            name="Echo strength"
            mixed={rooms.some((r) => r.strength !== rooms[0].strength)}
            value={rooms[0].strength * 100}
            min={1}
            max={100}
            step={1}
            unit="%"
            format={(v) => String(Math.round(v))}
            onChange={(v) => editClips(ids, (c) => (roomOf(c).kind === "none" ? null : { type: "updateClip", clipId: c.id, room: { ...roomOf(c), strength: v / 100 } }), `${coalesce}:room`)}
          />
        )}
        {lostUs >= 100_000 && (
          <div className="flex flex-col items-start gap-1.5">
            <p role="status" className="flex items-start gap-1.5 text-[12px] text-muted">
              <AlertTriangle size={14} className="mt-px shrink-0 text-warn" />
              {`The echo is cut off ${lost} s early, where the video ends.${shot ? "" : " Make the last picture longer to hear it all."}`}
            </p>
            {shot && (
              <Button
                className="ml-5"
                title="Adds a freeze frame at the end, so the video gets that much longer"
                {...(lock ? lockedProps(lock) : { onClick: () => void useEditor.getState().edit({ type: "freezeFrame", clipId: shot.id, atUs: shot.startUs + shot.durationUs - 1, durationUs: Math.ceil(lostUs) }) })}
              >
                {`Hold last frame for ${lost} s`}
              </Button>
            )}
          </div>
        )}
      </Section>
    </>
  );
}
