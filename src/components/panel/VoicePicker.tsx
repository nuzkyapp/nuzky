import { useEffect, useRef, useState, type ReactNode } from "react";
import { Check, ChevronDown, Info } from "lucide-react";
import { formatBytes } from "../settings/parts";
import type { VoiceInfo } from "../../lib/types";
import { Segmented } from "../ui";
import { TermsLink, VoiceSample } from "../VoiceTerms";

/** Asks for the voices of a language to be shown; asked again, `times` says so. */
export interface Listed {
  language: string;
  times: number;
}

const language = (v: VoiceInfo) => v.speaks.split(" (")[0];
/** An accent such as US, where one is known. */
const accent = (v: VoiceInfo) => v.speaks.match(/\((.+)\)/)?.[1];
const whole = (v: VoiceInfo) => formatBytes(v.sizeMb * 1e6);

/** What the natural voices ask of the computer, said before anything is downloaded. */
export const naturalNeeds = (v: VoiceInfo) => `Reading takes about ${formatBytes(v.memoryMb * 1e6).replace(".0", "")} of memory.`;

/** How much of a voice is here. */
const state = (v: VoiceInfo) => (v.downloadMb === 0 ? "Downloaded" : v.downloadMb < v.sizeMb ? `${formatBytes(v.downloadMb * 1e6)} left` : whole(v));

/** One voice: hear it, or read with it. */
function Voice({ voice, picked, size, onPick }: { voice: VoiceInfo; picked: boolean; size: boolean; onPick: () => void }) {
  return (
    <li className={`flex h-8 items-center rounded-lg pr-1.5 ${picked ? "bg-accent/[.18]" : "hover:bg-white/[.05]"}`}>
      <VoiceSample voice={voice} />
      <button type="button" aria-pressed={picked} onClick={onPick} data-pick-voice={voice.id} className="flex h-full min-w-0 flex-1 items-center gap-2 rounded-md pr-0.5 pl-1 text-left">
        <span className="shrink-0 text-[13px] font-medium text-fg">{voice.name}</span>
        <span className="min-w-0 flex-1 truncate text-[12px] text-muted">{[voice.sounds, accent(voice)].filter(Boolean).join(", ")}</span>
        {size && <span className="tabular shrink-0 text-[12px] text-muted">{state(voice)}</span>}
        {picked && <Check size={14} aria-hidden className="shrink-0 text-accent" />}
      </button>
    </li>
  );
}

function Kind({ title, aside, children, list }: { title: string; aside?: string; children: ReactNode; list?: ReactNode }) {
  return (
    <section className="mt-2.5">
      <h3 className="flex items-baseline justify-between gap-2 text-[12px] font-semibold text-fg">
        {title}
        {aside && <span className="tabular font-normal text-muted">{aside}</span>}
      </h3>
      <p className="mt-0.5 text-[12px] leading-4 text-muted">{children}</p>
      {list && <ul className="mt-1 -ml-1 flex flex-col">{list}</ul>}
    </section>
  );
}

/**
 * The voices to read with, by language, each heard before it is downloaded. It stands open until a voice was picked, then
 * closes to the one picked. Voices this computer cannot run are not listed, with the reason in their place.
 */
export function VoicePicker({ voices, value, listed, onChange }: { voices: VoiceInfo[]; value: string; listed: Listed | null; onChange: (id: string) => void }) {
  const voice = voices.find((v) => v.id === value);
  const languages = [...new Set(voices.map(language))];
  const [open, setOpen] = useState(!value);
  const [shown, setShown] = useState(voice ? language(voice) : languages[0]);
  const root = useRef<HTMLDivElement>(null);
  // A clip selected on the timeline, or a voice picked elsewhere, may speak another language.
  useEffect(() => {
    if (voice) setShown(language(voice));
  }, [voice]);
  useEffect(() => {
    if (!listed) return;
    setShown(listed.language);
    setOpen(true);
    requestAnimationFrame(() => root.current?.scrollIntoView({ block: "nearest" }));
  }, [listed]);
  const close = () => {
    setOpen(false);
    requestAnimationFrame(() => root.current?.querySelector<HTMLElement>("[data-voices-toggle]")?.focus());
  };
  const here = voices.filter((v) => language(v) === shown);
  const natural = here.filter((v) => v.natural);
  const light = here.filter((v) => !v.natural);
  const row = (v: VoiceInfo, size: boolean) => (
    <Voice
      key={v.id}
      voice={v}
      picked={v.id === value}
      size={size}
      onPick={() => {
        onChange(v.id);
        close();
      }}
    />
  );
  return (
    <div
      ref={root}
      className="shrink-0"
      data-voice-picker={open ? "open" : "closed"}
      onKeyDown={(e) => {
        if (e.key !== "Escape" || !open || !value) return;
        e.stopPropagation();
        close();
      }}
    >
      <h3 id="read-aloud-voice" className="mb-1.5 text-[12px] leading-4 text-muted">
        Voice
      </h3>
      {(value || !open) && (
        <div className="flex h-9 items-center gap-1 rounded-lg bg-white/[.09] pl-0.5 shadow-[inset_0_0_0_1px_rgb(255_255_255/.06),inset_0_1px_0_rgb(255_255_255/.06)]">
          {voice && <VoiceSample voice={voice} />}
          <button
            type="button"
            aria-expanded={open}
            aria-controls="read-aloud-voices"
            data-voices-toggle
            onClick={() => (open ? close() : setOpen(true))}
            className={`flex h-full min-w-0 flex-1 items-center gap-2 rounded-lg pr-2.5 text-left ${voice ? "pl-1" : "pl-2.5"}`}
          >
            <span className="shrink-0 truncate text-[13px] font-medium text-fg">{voice?.name ?? "A voice this Nuzky does not have"}</span>
            {voice && <span className="min-w-0 flex-1 truncate text-[12px] text-muted">{[voice.sounds, language(voice), voice.natural ? "natural" : "light"].join(", ")}</span>}
            <ChevronDown size={14} aria-hidden className={`ml-auto shrink-0 text-muted transition-transform duration-150 motion-reduce:transition-none ${open ? "rotate-180" : ""}`} />
          </button>
        </div>
      )}
      {open && (
        <div id="read-aloud-voices" role="group" aria-labelledby="read-aloud-voice" className={value ? "mt-2" : ""}>
          <Segmented label="Language" options={languages.map((name) => ({ id: name, label: name }))} value={shown} onChange={setShown} />
          {natural[0] &&
            (natural[0].notHere ? (
              <Kind title="Natural voices">{natural[0].notHere}</Kind>
            ) : (
              <Kind title="Natural voices" aside={natural[0].downloadMb === 0 ? "Downloaded" : `${state(natural[0])} for all`} list={natural.map((v) => row(v, false))}>
                They sound like a person and work on this Mac. {naturalNeeds(natural[0])}
              </Kind>
            ))}
          {light[0] && (
            <Kind title="Light voices" list={light.map((v) => row(v, true))}>
              They sound more like a computer, but are small and quick.
            </Kind>
          )}
        </div>
      )}
      {voice?.notHere && !open && (
        <p className="mt-2 flex items-start gap-1.5 text-[12px] leading-4 text-fg">
          <Info size={14} aria-hidden className="mt-px shrink-0 text-muted" />
          <span>{voice.notHere} Pick another voice.</span>
        </p>
      )}
      {voice?.caution && !open && (
        <p id="read-aloud-caution" className="mt-2 text-[12px] leading-4 text-muted">
          {voice.caution}
        </p>
      )}
      {voice?.terms && voice.downloadMb === 0 && !open && (
        <p className="mt-2 text-[12px] leading-4 text-fg">
          {voice.terms.duty} <TermsLink>Licence</TermsLink>
        </p>
      )}
    </div>
  );
}
