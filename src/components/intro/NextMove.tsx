import { isOnline } from "../../lib/onlineWords";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { ChevronDown } from "lucide-react";
import { useAgent } from "../../lib/agent";
import { useAgentCursor } from "../../lib/agentCursor";
import { lessMotion } from "../../lib/glide";
import { aiName, carryOn, choosingLanguage, cutRest, inWords, makeMove, speakLanguage, tryWordsAgain, useIntro, withAi, type Move } from "../../lib/intro";
import { keysOf, useKeyLabels, useKeys } from "../../lib/keys";
import { pausesIn } from "../../lib/nextMove";
import { setSpeechLanguage, useSpeech } from "../../lib/speech";
import { useEditor } from "../../lib/store";
import { MAC } from "../../lib/system";
import { SPEECH_LANGUAGES, languageName } from "../../lib/transcript";
import type { Project } from "../../lib/types";
import { Menu, ProgressBar } from "../ui";
import { Keycap } from "./Keycap";

const capital = (s: string) => s[0].toUpperCase() + s.slice(1);
const pausesText = (n: number) => `${capital(inWords(n))} ${n === 1 ? "pause" : "pauses"}`;

/** Long enough to see the key go down before the next thing to do takes its place. */
const PRESS_MS = 130;

/** `brief`: in place of `why` beside the progress in a narrow pane, where that one would be cut off. */
type Said = { id: string; title: string; why: string; brief?: string; key?: { chord?: string; stored?: string[]; label: string; pointer?: boolean; run?: () => void } };

/** Which of the kept pauses it is, so the line names what stays. */
function keptText(project: Project, kept: string[]) {
  const all = pausesIn(project);
  const mine = all.filter((p) => kept.includes(p.key));
  if (mine.length === 0) return "Click a dashed pause to keep it.";
  if (mine.length > 1) return `${capital(inWords(mine.length))} stay. Click one again to cut it.`;
  const length = (p: { startUs: number; endUs: number }) => p.endUs - p.startUs;
  const others = all.filter((p) => p !== mine[0]).map(length);
  const which = others.every((l) => l > length(mine[0])) ? "The short one" : others.every((l) => l < length(mine[0])) ? "The long one" : "That one";
  return `${which} stays. Click it again to cut it.`;
}

/** What the row says for the step, and the key that makes its move. */
function useSaid(move: Move, project: Project): Said {
  const { key } = useKeyLabels();
  const saved = useKeys();
  const kept = useIntro((s) => s.kept);
  const cut = useIntro((s) => s.cut);
  const words = useIntro((s) => s.words);
  const chosen = useIntro((s) => s.chosen);
  const captions = useIntro((s) => !!s.captions);
  const making = useIntro((s) => s.making);
  const downloadMb = useIntro((s) => s.downloadMb);
  const online = useIntro((s) => s.online);
  const asked = useIntro((s) => s.asked);
  const ai = useIntro(withAi);
  const showing = useAgentCursor((s) => s.held !== null);
  const working = useAgent((s) => s.status !== "idle") || showing;
  const talked = useAgent((s) => s.items.length > 0);
  const aiRun = useEditor((s) => s.aiRun);
  const downloading = useDownload() !== null;
  const { step, left } = move;

  if (working || aiRun) {
    const name = working ? aiName() : "AI";
    const why = "Stop keeps what is cut. One Undo takes all of it back.";
    if (asked?.total == null) return { id: "working", title: `${name} is editing`, why };
    const done = Math.max(0, asked.total - left.length);
    if (step === "captions") return { id: "cut", title: asked.total === 1 ? "The pause is gone" : `All ${inWords(asked.total)} pauses are gone`, why: `${name} is wrapping up. One Undo takes all of it back.` };
    return { id: "working", title: done === 0 ? `${name} is on it` : `${name} is cutting, ${done} of ${asked.total}`, why };
  }
  if (step === "listen") {
    const n = pausesIn(project).length;
    return { id: step, title: "Listening for silence", why: `${n > 0 ? `${pausesText(n)} so far. ` : ""}You can play the video meanwhile.` };
  }
  if (step === "split" || step === "free") {
    const split = { chord: key("split"), stored: keysOf("split", saved), label: "Split at the playhead", run: () => void makeMove() };
    return step === "split"
      ? { id: step, title: "Cut where you stop talking", why: "The dashed parts are silence.", key: split }
      : { id: step, title: "No long pauses. Split anywhere you like", why: "Click the timeline to move the playhead, then cut.", key: split };
  }
  if (step === "trim") {
    const chord = key("deleteLeft");
    const name = chord?.replace(/\+(?!$)/g, MAC ? " " : "+") ?? "Trim left";
    return { id: step, title: "Drop the silence", why: `${name} removes everything left of the playhead, up to your last cut.`, key: { chord, stored: keysOf("deleteLeft", saved), label: "Trim left of the playhead", run: () => void makeMove() } };
  }
  if (step === "rest") {
    const first = cut === null;
    const count = first ? (left.length === 1 ? "the pause" : `the ${inWords(left.length)} pauses`) : `the other ${inWords(left.length)}`;
    const enter = { chord: "Enter", stored: ["Enter"], run: () => void cutRest() };
    return ai
      ? { id: "ask", title: first ? `Ask to cut ${count}` : `Ask for ${count}`, why: first ? "Your AI cuts them in one go." : "Same cuts you just made, in one go.", key: { ...enter, label: "Send the request to the AI" } }
      : { id: "rest", title: `Cut ${count}`, why: keptText(project, kept), key: { ...enter, label: `Cut ${count}` } };
  }
  if (making) return { id: "making", title: "These captions stay", why: "The whole editor comes next." };
  if (captions) return { id: "captions", title: "Click a style to keep the captions", why: talked ? "Your words, already timed to your voice." : online ? "Written by ElevenLabs from your voice." : `Written on this ${MAC ? "Mac" : "computer"} from your voice. No AI account.`, key: { pointer: true, label: "" } };
  if (words.state === "failed")
    return words.downloading
      ? { id: "offline", title: "Captions need the internet once", why: `Nuzky downloads the speech model${downloadMb > 0 ? ` (${downloadMb} MB)` : ""} only once. Captions wait for you in Tools.`, brief: "They wait for you in Tools." }
      : { id: "offline", title: "The captions didn't come out", why: words.message || "Try again, or make them later in Tools." };
  return {
    id: "waiting",
    title: "Captions are on their way",
    why: chosen ? "Your style is picked. They come in it by themselves." : downloading ? "Pick a style now. The speech model downloads only once." : online ? "Pick a style now. ElevenLabs is writing down what you say." : "Pick a style now. Nuzky is writing down what you say.",
    brief: chosen ? "Your style is picked." : "Pick a style now.",
  };
}

/** How much of the speech model is here while it downloads, from 0 to 1; null while nothing downloads. */
function useDownload(): number | null {
  return useEditor((s) => {
    const job = Object.values(s.jobs).find((j) => j.kind === "transcript" && j.status === "running");
    return job?.phase === "Downloading speech model" ? job.progress : null;
  });
}

function LanguageMenu() {
  const language = useSpeech((s) => s.language);
  const started = useIntro((s) => s.words.state !== "off");
  const [menu, setMenu] = useState<{ x: number; y: number; width: number; keyboard: boolean } | null>(null);
  const button = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    choosingLanguage(!!menu);
    return () => choosingLanguage(false);
  }, [menu]);
  const nameOf = (code: string) => (code === "auto" ? "Any language" : languageName(code));
  return (
    <div className="flex shrink-0 items-center gap-3">
      <span id="intro-speak" className="text-[14px] text-muted">
        You speak
      </span>
      <button
        ref={button}
        id="intro-language"
        type="button"
        data-menu
        aria-haspopup="menu"
        aria-expanded={!!menu}
        aria-labelledby="intro-speak intro-language"
        onClick={(e) => {
          const box = e.currentTarget.getBoundingClientRect();
          setMenu(menu ? null : { x: box.right, y: box.bottom + 4, width: box.width, keyboard: e.detail === 0 });
        }}
        className="flex h-9 max-w-[190px] items-center gap-1.5 rounded-full bg-white/[.08] pr-3 pl-4 text-[14px] font-semibold text-fg transition-colors duration-[120ms] hover:bg-white/[.13]"
      >
        <span className="truncate">{nameOf(language)}</span>
        <ChevronDown size={15} aria-hidden className="shrink-0 text-muted" />
      </button>
      {menu && (
        <Menu
          items={SPEECH_LANGUAGES.map(([code]) => ({
            label: nameOf(code),
            checked: code === language,
            run: () => {
              if (code === language) return;
              setSpeechLanguage(code);
              void speakLanguage(started);
            },
          }))}
          label="You speak"
          at={{ x: menu.x, y: menu.y, align: "end" }}
          keyboard={menu.keyboard}
          minWidth={menu.width}
          onClose={() => {
            setMenu(null);
            button.current?.focus({ preventScroll: true });
          }}
        />
      )}
    </div>
  );
}

const LINK = "rounded text-[14px] font-medium whitespace-nowrap text-accent hover:underline";

/** How far the words are, and the ways on without them. */
function Waiting({ narrow }: { narrow: boolean }) {
  const words = useIntro((s) => s.words);
  const downloadMb = useIntro((s) => s.downloadMb);
  const download = useDownload();
  const progress = useEditor((s) => Object.values(s.jobs).find((j) => j.kind === "transcript" && j.status === "running")?.progress ?? 0);
  const phase = useEditor((s) => Object.values(s.jobs).find((j) => j.kind === "transcript" && j.status === "running")?.phase);
  if (words.state === "failed")
    return (
      <div className="flex shrink-0 items-center gap-5">
        <button type="button" onClick={tryWordsAgain} className={LINK}>
          Try again
        </button>
        <button type="button" onClick={carryOn} className={LINK}>
          Continue
        </button>
      </div>
    );
  const part = download ?? progress;
  const price = isOnline(phase) ? phase?.split(", ")[1] : null;
  const label = download !== null && downloadMb > 0 ? `${Math.round(download * downloadMb)} of ${downloadMb} MB` : price ? price[0].toUpperCase() + price.slice(1) : part > 0 ? `${Math.round(part * 100)} %` : "Starting";
  return (
    <div className={`flex shrink-0 flex-col gap-[9px] ${narrow ? "w-[230px]" : "w-[300px]"}`}>
      <div className="flex items-baseline justify-between gap-3">
        <span className="tabular text-[14px] leading-4 font-semibold whitespace-nowrap text-fg">{label}</span>
        <button type="button" onClick={carryOn} className={`${LINK} leading-4`}>
          {narrow ? "Don't wait" : "Continue without waiting"}
        </button>
      </div>
      <ProgressBar value={part} label={download !== null ? "Downloading the speech model" : "Recognising speech"} className="h-1.5! rounded-[3px] bg-white/[.14]!" />
    </div>
  );
}

/**
 * The next move, in the timeline's toolbar: the key that makes it and what it does. While there are no tools yet it stands
 * over the playhead of the move, `at` px from the pane's left edge, else right of them.
 */
export function NextMove({ move, project, at, width, floating }: { move: Move; project: Project; at: number | null; /** Of the pane. */ width: number; floating: boolean }) {
  const said = useSaid(move, project);
  const [shown, setShown] = useState(said.id);
  const working = said.id === "working";
  const closes = useIntro((s) => s.closing !== null) && !working;
  const last = useRef({ said, at, floating });
  if (!closes && (said.id === shown || floating !== last.current.floating)) last.current = { said, at, floating };
  const { said: now, at: over } = last.current;
  const closed = useRef(false);
  const pressed = !!now.key?.chord;
  useEffect(() => {
    if (closes) return void (closed.current = true);
    const waits = pressed && !closed.current && !lessMotion();
    closed.current = false;
    if (said.id === shown) return;
    const timer = window.setTimeout(() => setShown(said.id), waits ? PRESS_MS : 0);
    return () => window.clearTimeout(timer);
  }, [said.id, shown, closes, pressed]);
  const narrow = width < 1100;
  const why = (narrow && now.brief) || now.why;
  const row = useRef<HTMLDivElement>(null);
  const [rowW, setRowW] = useState(0);
  useLayoutEffect(() => setRowW(row.current?.offsetWidth ?? 0), [now.id, now.title, why, width]);
  const right = now.id === "listen" ? "language" : now.id === "waiting" || now.id === "offline" ? "waiting" : null;
  const x = floating ? Math.max(14, Math.min(width - rowW - 14, over === null ? 22 : over - 21)) : 0;
  return (
    <>
      <div
        ref={row}
        data-intro-move={now.id}
        data-leaves
        className={`flex min-w-0 items-center gap-3.5 ${floating ? "absolute top-1/2 left-0 -mt-[21px] h-[42px] transition-transform duration-[480ms] ease-[cubic-bezier(0.32,0.72,0,1)] motion-reduce:transition-none" : "ml-5 flex-1"}`}
        style={floating ? { transform: `translateX(${x}px)` } : undefined}
      >
        {now.key && <Keycap key={`${now.id} key`} chord={now.key.chord} stored={now.key.stored} label={now.key.label} pointer={now.key.pointer} onClick={now.key.run} />}
        <div key={now.id} role="status" aria-live="polite" className={`flex min-w-0 flex-col gap-px ${floating ? "whitespace-nowrap" : ""}`}>
          <p className="intro-rise truncate text-[18px] leading-[22px] font-bold tracking-[-0.5px] text-fg [@media(max-height:720px)]:text-[16px] [@media(max-height:720px)]:leading-[19px]">{now.title}</p>
          <p title={floating ? undefined : now.why} className="intro-rise truncate text-[13px] leading-[17px] text-muted [animation-delay:40ms] [@media(max-height:720px)]:leading-4">
            {why}
          </p>
        </div>
      </div>
      {right && <div className={floating ? "absolute inset-y-0 right-4 flex items-center" : "flex items-center pr-1 pl-4"}>{right === "language" ? <LanguageMenu /> : <Waiting narrow={narrow} />}</div>}
    </>
  );
}

