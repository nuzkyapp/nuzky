import { useEffect, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { Check, ChevronDown, Info, Mic } from "lucide-react";
import { plainError } from "../../lib/api";
import { loadElevenLabs, useElevenLabs } from "../../lib/elevenlabs";
import { loadOwnSetup, openOwnVoice, useOwnVoice } from "../../lib/ownVoice";
import { refreshOnlineVoices, toggleSample, useReadAloud } from "../../lib/readAloud";
import { stopPreview, useSounds } from "../../lib/sounds";
import { ON_THIS_COMPUTER } from "../../lib/system";
import type { VoiceInfo } from "../../lib/types";
import { chosenLanguages } from "../../lib/chosenLanguages";
import { inLanguage, languagesOf, voicesIn, yoursFirst } from "../../lib/languages";
import { formatBytes } from "../settings/parts";
import { ElevenLabsKey } from "../ElevenLabsKey";
import { Button } from "../ui";
import { TermsLink, VoiceSample, naturalNeeds } from "../VoiceTerms";
import { LanguageSelect } from "./LanguageSelect";
import { openWebPage } from "../WebPage";

/** Asks for the voices of a language to be shown; asked again, `times` says so. */
export interface Listed {
  /** Its code. */
  language: string;
  times: number;
}

const language = (v: VoiceInfo) => v.speaks.split(" (")[0];
/** An accent such as US, where one is known. */
const accent = (v: VoiceInfo) => v.speaks.match(/\((.+)\)/)?.[1];

/** Whether it can be heard now: a voice of one's own says its sample itself, so it needs its model. */
const hears = (v: VoiceInfo) => !v.own || v.downloadMb === 0;

/** How many ElevenLabs voices show before Show all, the user's own first. */
const FEW = 4;

/** How much of a voice is here. */
const state = (v: VoiceInfo) => (v.downloadMb === 0 ? "Downloaded" : `${formatBytes(v.downloadMb * 1e6)} ${v.started ? "left" : "download"}`);

/** Up and Down go from voice to voice; Space plays the one with the focus, and Enter picks it. */
function byKeys(e: KeyboardEvent<HTMLElement>, names: HTMLElement[], voices: VoiceInfo[]) {
  const at = names.indexOf(document.activeElement as HTMLElement);
  if (at < 0) return;
  if (e.key === "ArrowDown") names[at + 1]?.focus();
  else if (e.key === "ArrowUp") names[at - 1]?.focus();
  else if (e.key === " ") {
    const voice = voices.find((v) => v.id === names[at].dataset.pickVoice);
    if (voice && hears(voice) && !e.repeat) toggleSample(voice);
  } else return;
  e.preventDefault();
  e.stopPropagation();
}

/** One voice: hear it, or read with it. */
function Voice({ voice, picked, size, onPick }: { voice: VoiceInfo; picked: boolean; size: boolean; onPick: () => void }) {
  return (
    <li className={`flex h-8 items-center rounded-lg ${picked ? "bg-accent/[.18]" : "hover:bg-white/[.05]"}`}>
      {hears(voice) ? <VoiceSample voice={voice} /> : <span className="w-7 shrink-0" />}
      <button type="button" aria-pressed={picked} onClick={onPick} data-pick-voice={voice.id} className="flex h-full min-w-0 flex-1 items-center gap-2 rounded-lg pl-1 text-left -outline-offset-2">
        <span className="shrink-0 text-[13px] font-medium text-fg">{voice.name}</span>
        <span className="min-w-0 flex-1 truncate text-[12px] text-muted">{[voice.sounds, accent(voice)].filter(Boolean).join(", ")}</span>
        {size && <span className="tabular shrink-0 text-[12px] text-muted">{state(voice)}</span>}
        {picked && <Check size={14} aria-hidden className="mr-1.5 shrink-0 text-accent" />}
      </button>
    </li>
  );
}

function Kind({ title, tag, aside, children, list }: { title: string; /** A muted word after the title. */ tag?: string; aside?: string; children: ReactNode; list?: ReactNode }) {
  return (
    <section className="mt-2.5">
      <h3 className="flex items-baseline justify-between gap-2 text-[12px] font-semibold text-fg">
        <span>
          {title}
          {tag && <span className="ml-1.5 font-normal text-muted">{tag}</span>}
        </span>
        {aside && <span className="tabular font-normal text-muted">{aside}</span>}
      </h3>
      <div className="mt-0.5 text-[12px] leading-4 text-muted">{children}</div>
      {list && <ul className="mt-1 -ml-1 flex flex-col">{list}</ul>}
    </section>
  );
}

/**
 * The voices to read with, by language, each heard before it is downloaded. It stands open until a voice was picked, then
 * closes to the one picked. Voices this computer cannot run are not listed, with the reason in their place.
 */
export function VoicePicker({ voices, value, listed, onChange, onShown }: { voices: VoiceInfo[]; value: string; listed: Listed | null; onChange: (id: string) => void; /** The language shown, for what the text field asks for. */ onShown: (language: string) => void }) {
  const voice = voices.find((v) => v.id === value);
  const languages = languagesOf(voices);
  const [open, setOpen] = useState(!value);
  const [asked, setShown] = useState(voice?.language);
  // Without the account its languages are gone too.
  const shown = languages.find(([code]) => code === asked)?.[0] ?? yoursFirst(languages, chosenLanguages(), navigator.languages).yours[0]?.[0] ?? "en";
  const root = useRef<HTMLDivElement>(null);
  // A clip selected on the timeline, or a voice picked elsewhere, may speak another language. Listing the voices again
  // leaves the language the user looks at.
  const speaks = voice?.language;
  useEffect(() => {
    if (speaks) setShown(speaks);
  }, [value, speaks]);
  const shownName = languages.find(([code]) => code === shown)?.[1] ?? "English";
  useEffect(() => onShown(shownName), [onShown, shownName]);
  useEffect(() => {
    if (!listed) return;
    setShown(listed.language);
    setOpen(true);
    requestAnimationFrame(() => root.current?.querySelector<HTMLElement>("[data-pick-voice]")?.focus());
  }, [listed]);
  const close = () => {
    setOpen(false);
    requestAnimationFrame(() => root.current?.querySelector<HTMLElement>("[data-voices-toggle]")?.focus());
  };
  const playing = useSounds((s) => voices.find((v) => s.preview?.id === `voice:${v.id}`));
  const names = () => [...(root.current?.querySelectorAll<HTMLElement>("[data-pick-voice]") ?? [])];
  const here = voicesIn(voices, shown);
  const natural = here.filter((v) => v.natural);
  const untried = natural.some((v) => v.caution);
  const own = here.filter((v) => v.own);
  const online = here.filter((v) => v.elevenlabs);
  const light = here.filter((v) => !v.natural && !v.own && !v.elevenlabs);
  const [allOnline, setAllOnline] = useState(false);
  const [connects, setConnects] = useState(false);
  const account = useElevenLabs((s) => s.account);
  const onlineFailed = useReadAloud((s) => s.onlineFailed);
  useEffect(() => {
    void loadElevenLabs();
    void refreshOnlineVoices();
  }, []);
  const pickedOnline = online.findIndex((v) => v.id === value);
  const listedOnline = allOnline || pickedOnline >= FEW ? online : online.slice(0, FEW);
  const setup = useOwnVoice((s) => s.setup);
  useEffect(() => void loadOwnSetup(), []);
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
  const noNatural = !!natural[0]?.notHere;
  const connect = account === null && (
    <Kind title="ElevenLabs">
      {noNatural ? "Voices that sound like a person, in many more languages, on any computer." : "Voices that sound like a person, in many more languages."} ElevenLabs charges your account for them.
      {connects ? (
        <div className="mt-2">
          <ElevenLabsKey />
        </div>
      ) : (
        <Button className="mt-2 h-7 px-2.5 text-[12px]" onClick={() => setConnects(true)}>
          Connect ElevenLabs…
        </Button>
      )}
    </Kind>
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
      <div className="mb-1.5 flex justify-between gap-2 text-[12px] leading-4 text-muted">
        <h3 id="read-aloud-voice">Voice</h3>
        {playing && (
          <button type="button" className="font-medium text-accent hover:underline" onClick={stopPreview} data-voice-playing>
            Stop {playing.name}
          </button>
        )}
      </div>
      {(value || !open) && (
        <div className="flex h-9 items-center gap-1 rounded-lg bg-white/[.09] pl-0.5 shadow-[inset_0_0_0_1px_rgb(255_255_255/.06),inset_0_1px_0_rgb(255_255_255/.06)]">
          {voice && hears(voice) && <VoiceSample voice={voice} />}
          <button
            type="button"
            aria-expanded={open}
            aria-controls="read-aloud-voices"
            data-voices-toggle
            onClick={() => (open ? close() : setOpen(true))}
            className={`flex h-full min-w-0 flex-1 items-center gap-2 rounded-lg pr-2.5 text-left -outline-offset-2 ${voice && hears(voice) ? "pl-1" : "pl-2.5"}`}
          >
            <span className="shrink-0 truncate text-[13px] font-medium text-fg">{voice?.name ?? "A voice this Nuzky does not have"}</span>
            {voice && <span className="min-w-0 flex-1 truncate text-[12px] text-muted">{[voice.sounds, language(voice), voice.own ? null : voice.elevenlabs ? "ElevenLabs" : voice.natural ? "natural" : "light"].filter(Boolean).join(", ")}</span>}
            <ChevronDown size={14} aria-hidden className={`ml-auto shrink-0 text-muted transition-transform duration-150 motion-reduce:transition-none ${open ? "rotate-180" : ""}`} />
          </button>
        </div>
      )}
      {open && (
        <div id="read-aloud-voices" role="group" aria-labelledby="read-aloud-voice" className={value ? "mt-2" : ""} onKeyDown={(e) => byKeys(e, names(), voices)}>
          <LanguageSelect
            aria-label="Language of the voice"
            languages={languages}
            value={shown}
            onChange={(code) => {
              setShown(code);
              if (voice?.elevenlabs) onChange(inLanguage(voice.id, code));
            }}
          />
          {online.length > 0 && (
            <Kind title="ElevenLabs" list={listedOnline.map((v) => row(v, false))}>
              Your text is sent to ElevenLabs.
              {listedOnline.length < online.length && (
                <button type="button" className="ml-1.5 font-medium text-accent hover:underline" onClick={() => setAllOnline(true)}>
                  Show all {online.length}
                </button>
              )}
            </Kind>
          )}
          {account && online.length === 0 && onlineFailed && (
            <Kind title="ElevenLabs">
              <span role="alert" className="select-text text-fg">
                {plainError(onlineFailed)}
              </span>
              {onlineFailed.startsWith("KEY_NOT_ALLOWED") && (
                <Button className="mt-2 h-7 px-2.5 text-[12px]" onClick={() => openWebPage("elevenLabsKeys")}>
                  Open keys
                </Button>
              )}
            </Kind>
          )}
          {natural[0] &&
            (natural[0].notHere ? (
              <Kind title="Natural voices">{natural[0].notHere}</Kind>
            ) : (
              <Kind title="Natural voices" tag={untried ? "Experimental" : undefined} aside={state(natural[0])} list={natural.map((v) => row(v, false))}>
                {untried ? `Nobody has properly tried them in ${shownName} yet. They work` : "They sound like a person and work"} {ON_THIS_COMPUTER}. {natural[0].downloadMb > 0 && !natural[0].started && "One download brings them in every language. "}
                {naturalNeeds(natural[0])}
              </Kind>
            ))}
          {noNatural && connect}
          {shown === "en" && setup && (setup.notHere ? (
            <Kind title="Your own voice">{setup.notHere}</Kind>
          ) : (
            <Kind title="Your own voice" aside={setup.downloadMb > 0 ? `${formatBytes(setup.downloadMb * 1e6)} download` : undefined} list={own.length > 0 && own.map((v) => row(v, false))}>
              A computer voice that sounds like you, from half a minute of reading into the microphone.
              <Button className="mt-2 h-7 gap-1.5 px-2.5 text-[12px]" onClick={() => void openOwnVoice()} data-own-voice-open>
                <Mic size={13} /> {own.length > 0 ? "Make another…" : "Make your own voice…"}
              </Button>
            </Kind>
          ))}
          {light[0] && (
            <Kind title="Light voices" list={light.map((v) => row(v, true))}>
              They sound more like a computer{light.some((v) => v.caution) && " and get some words wrong"}, but work on any computer.
            </Kind>
          )}
          {!noNatural && connect}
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
      {voice?.own && !open && <p className="mt-2 text-[12px] leading-4 text-fg">Where you publish it, say that a computer made the voice.</p>}
      {voice?.terms && voice.downloadMb === 0 && !open && (
        <p className="mt-2 text-[12px] leading-4 text-fg">
          {voice.terms.duty} <TermsLink>Licence</TermsLink>
        </p>
      )}
    </div>
  );
}
