import { useEffect, useRef, useState, type ReactNode } from "react";
import { ChevronDown, ChevronRight, Loader2, TriangleAlert, WandSparkles, X } from "lucide-react";
import { api, plainError } from "../../lib/api";
import { loadAgents, useAgent } from "../../lib/agent";
import { about, loadElevenLabs, useElevenLabs } from "../../lib/elevenlabs";
import { MAKER_NAMES, makeSound, pickMaker, setDraft, useSounds } from "../../lib/sounds";
import type { SoundKind, SoundMaker } from "../../lib/types";
import { ChatGptLogo } from "../ChatGptLogo";
import { ElevenLabsKey } from "../ElevenLabsKey";
import { ElevenLabsLogo } from "../ElevenLabsLogo";
import { openWebPage } from "../WebPage";
import { Button, ElapsedSince, IconButton, LockReason, Menu, Segmented } from "../ui";

const LENGTHS: Record<SoundKind, number[]> = { effect: [2, 5, 10, 30], music: [15, 30, 60, 120] };
/** How much the description may hold, as `make` in crates/mcp/src/sounds.rs takes it. */
const MAX_DESCRIPTION = 1000;

const lengthLabel = (seconds: number) => (seconds < 60 ? `${seconds} s` : `${seconds / 60} min`);

/** How long the made sound will be, as a small button that opens the choices. */
function LengthMenu({ kind, seconds, onChange }: { kind: SoundKind; seconds: number; onChange: (seconds: number) => void }) {
  const [menu, setMenu] = useState<{ x: number; y: number; keyboard: boolean; opener: HTMLElement } | null>(null);
  return (
    <>
      <button
        type="button"
        aria-haspopup="menu"
        aria-expanded={!!menu}
        aria-label={`Length: ${lengthLabel(seconds)}`}
        title="Length"
        onClick={(e) => {
          const r = e.currentTarget.getBoundingClientRect();
          setMenu({ x: r.left, y: r.bottom + 4, keyboard: e.detail === 0, opener: e.currentTarget });
        }}
        className="tabular -ml-1.5 flex h-7 shrink-0 items-center gap-1 rounded-md px-1.5 text-[12px] font-medium text-fg/85 transition-colors duration-[120ms] ease-out hover:bg-white/[.08] hover:text-fg aria-expanded:bg-white/[.08] aria-expanded:text-fg"
      >
        {lengthLabel(seconds)}
        <ChevronDown size={12} className="text-muted" />
      </button>
      {menu && (
        <Menu
          label="Length"
          at={menu}
          keyboard={menu.keyboard}
          minWidth={120}
          onClose={() => {
            menu.opener.focus({ preventScroll: true });
            setMenu(null);
          }}
          items={LENGTHS[kind].map((length) => ({ label: lengthLabel(length), checked: length === seconds, run: () => onChange(length) }))}
        />
      )}
    </>
  );
}

/** Who can make sounds now, and the one chosen: the user's last choice, else the one they have set up. */
function useMaker() {
  const agents = useAgent((s) => s.agents);
  const account = useElevenLabs((s) => s.account);
  const chosen = useSounds((s) => s.maker);
  useEffect(() => {
    if (!agents) void loadAgents();
  }, [agents]);
  useEffect(() => void loadElevenLabs(), []);
  const ready: Record<SoundMaker, boolean> = { openrouter: false, chatgpt: !!agents?.some((a) => a.id === "codex" && a.path), elevenlabs: !!account };
  const maker: SoundMaker = chosen ?? (!ready.chatgpt && ready.elevenlabs ? "elevenlabs" : "chatgpt");
  // Until both were looked for, nothing says that one is missing.
  const known = maker === "chatgpt" ? agents !== null : account !== undefined;
  return { maker, ready: ready[maker], known, account };
}

const ROW = "flex w-full items-center gap-2.5 rounded-[10px] bg-white/[.05] px-3 text-left shadow-[inset_0_0_0_1px_rgb(255_255_255/.08)]";

/** What went wrong or is missing, in the place of the price, with the one thing that helps. */
function Trouble({ children, action }: { children: ReactNode; action?: ReactNode }) {
  return (
    <div role="alert" className="mt-2.5 flex min-h-7 items-center gap-2 text-[12px] leading-4 text-fg">
      <TriangleAlert size={14} className="shrink-0 text-warn" />
      <span className="min-w-0 flex-1 select-text">{children}</span>
      {action}
    </div>
  );
}

function Failure({ maker, text }: { maker: SoundMaker; text: string }) {
  const page = (label: string, open: () => void) => (
    <Button className="h-7 shrink-0 text-[12px]" onClick={open}>
      {label}
    </Button>
  );
  if (text.startsWith("OUT_OF_CREDITS")) return <Trouble action={page("Add credits", () => openWebPage("elevenLabsCredits"))}>Not enough credits.</Trouble>;
  if (text.startsWith("KEY_NOT_ALLOWED")) return <Trouble action={page("Open keys", () => openWebPage("elevenLabsKeys"))}>{plainError(text)}</Trouble>;
  if (text.startsWith("SOUND_REFUSED")) return <Trouble>{MAKER_NAMES[maker]} wouldn't make this. Try other words.</Trouble>;
  return <Trouble>{plainError(text)}</Trouble>;
}

/** The new sound: what to hear, who makes it, how long it is, what it costs and Make. */
function Maker({ kind }: { kind: SoundKind }) {
  const { description, seconds } = useSounds((s) => s.draft[kind]);
  const making = useSounds((s) => s.making);
  const failed = useSounds((s) => s.makeError);
  const { maker, ready, known, account } = useMaker();
  const here = making?.kind === kind ? making : null;
  const what = kind === "music" ? "music" : "sound";
  const failure = !here && failed?.kind === kind && failed.maker === maker ? failed.text : null;
  const field = useRef<HTMLTextAreaElement>(null);
  useEffect(() => field.current?.focus({ preventScroll: true }), []);
  const blocker = making && !here ? "Another sound is being made" : !description.trim() ? `Describe the ${what} first` : null;
  const make = () => {
    if (!blocker && !here && ready) void makeSound(kind, maker);
  };
  const minute = kind === "music" ? account?.prices.musicMinute : account?.prices.effectMinute;
  return (
    <section aria-label={`New ${what}`} className="mx-1.5 rounded-[10px] bg-white/[.035] p-3 shadow-[inset_0_0_0_1px_rgb(255_255_255/.07)]">
      <div className="-mt-1 -mr-1.5 mb-1.5 flex items-center justify-between">
        <h3 className="text-[13px] font-semibold text-fg">New {what}</h3>
        <IconButton label="Back to the library (Esc)" className="h-7 w-7" onClick={() => setDraft(kind, { state: "closed" })}>
          <X size={14} />
        </IconButton>
      </div>
      <textarea
        ref={field}
        value={here?.description ?? description}
        disabled={!!here}
        rows={2}
        maxLength={MAX_DESCRIPTION}
        placeholder={kind === "music" ? "Calm piano with soft vinyl noise" : "An old wooden door creaks open"}
        aria-label={`Describe the ${what}`}
        onChange={(e) => {
          setDraft(kind, { description: e.target.value });
          useSounds.setState({ makeError: null });
        }}
        onKeyDown={(e) => {
          if (e.key === "Escape") return;
          e.stopPropagation();
          if (e.key !== "Enter" || e.shiftKey || e.nativeEvent.isComposing) return;
          e.preventDefault();
          make();
        }}
        className="scroll-shown mb-2 block max-h-[104px] min-h-[52px] w-full resize-none rounded-lg border border-white/[.08] bg-white/[.055] px-2.5 py-2 text-[13px] leading-[18px] text-fg outline-none [field-sizing:content] placeholder:text-muted focus:border-accent disabled:opacity-40"
      />
      <Segmented
        label="Made by"
        value={here?.maker ?? maker}
        onChange={pickMaker}
        disabled={!!here}
        disabledReason="Wait until the sound is made, or stop it"
        options={(["chatgpt", "elevenlabs"] as const).map((id) => ({
          id,
          label: (
            <span className="flex items-center justify-center gap-1.5">
              {id === "chatgpt" ? <ChatGptLogo size={14} /> : <ElevenLabsLogo size={12} />}
              {MAKER_NAMES[id]}
            </span>
          ),
        }))}
      />
      {here ? (
        <div className="mt-2.5 flex h-7 items-center gap-2 text-[12px] text-fg/85" role="status">
          <Loader2 size={14} className="shrink-0 animate-spin text-accent" />
          <span className="tabular min-w-0 flex-1 truncate">
            Making · <ElapsedSince start={here.startedAt} />
          </span>
          {/* Stop and Make take each other's place, so the second click of a double click on one lands on the other and must do nothing. */}
          <Button className="h-7 text-[12px]" aria-label={`Stop making ${here.description}`} onClick={(e) => e.detail <= 1 && api.soundCancel("make-sound")}>
            Stop
          </Button>
        </div>
      ) : !known ? (
        <div className="mt-2.5 h-7" />
      ) : ready ? (
        <>
          {failure && <Failure maker={maker} text={failure} />}
          <div className="mt-2.5 flex h-7 items-center gap-2.5">
            <LengthMenu kind={kind} seconds={seconds} onChange={(length) => setDraft(kind, { seconds: length })} />
            <span className="min-w-0 flex-1 truncate text-[12px] text-muted">{maker === "chatgpt" ? "Uses your ChatGPT plan" : minute && about((minute * seconds) / 60)}</span>
            <Button variant="primary" className="h-7 px-3 text-[12px]" disabled={!!blocker} disabledReason={blocker ?? undefined} onClick={(e) => e.detail <= 1 && make()} data-make>
              Make
            </Button>
          </div>
        </>
      ) : maker === "chatgpt" ? (
        <Trouble
          action={
            <Button className="h-7 shrink-0 text-[12px]" onClick={() => openWebPage("codexSetup")}>
              Set up
            </Button>
          }
        >
          ChatGPT needs Codex on this computer.
        </Trouble>
      ) : (
        <div className="mt-2.5">
          <p className="mb-2 text-[12px] leading-4 text-muted">ElevenLabs charges your account, about 1¢ for a 5 s sound.</p>
          <ElevenLabsKey onConnected={() => field.current?.focus()} />
        </div>
      )}
    </section>
  );
}

/** Where a new sound is made by ChatGPT or ElevenLabs: a row that opens the form, and once it is made the description in one line, so the sound shows under it. */
export function MakeSound({ kind }: { kind: SoundKind }) {
  const typed = useSounds((s) => s.search[kind].query.trim());
  const { state, description } = useSounds((s) => s.draft[kind]);
  const opener = useRef<HTMLButtonElement>(null);
  const was = useRef(state);
  // The form went away with the keyboard in it, so the keyboard goes to what took its place.
  useEffect(() => {
    if (was.current !== "closed" && state === "closed") opener.current?.focus({ preventScroll: true });
    was.current = state;
  }, [state]);
  return (
    // Making a sound edits no project, so an agent's run does not lock it.
    <LockReason.Provider value={null}>
      <div
        data-make-sound={kind}
        className="mb-2 shrink-0"
        onKeyDown={(e) => {
          if (e.key !== "Escape" || state === "closed") return;
          e.preventDefault();
          e.stopPropagation();
          setDraft(kind, { state: "closed" });
        }}
      >
        {state === "open" ? (
          <Maker kind={kind} />
        ) : state === "done" ? (
          <div className="mx-1.5">
            <div className={`${ROW} h-11 pr-1.5`}>
              <span className="min-w-0 flex-1 truncate text-[13px] text-fg" title={description}>
                {description}
              </span>
              <Button className="h-7 text-[12px]" onClick={() => setDraft(kind, { state: "open" })}>
                Edit
              </Button>
              <IconButton label="Back to the library (Esc)" className="h-7 w-7" onClick={() => setDraft(kind, { state: "closed" })}>
                <X size={14} />
              </IconButton>
            </div>
          </div>
        ) : (
          <div className="px-1.5">
            <button
              ref={opener}
              type="button"
              onClick={() => setDraft(kind, { state: "open", ...(typed && { description: typed }) })}
              className={`${ROW} h-[52px] transition-colors duration-[120ms] ease-out hover:bg-white/[.09]`}
            >
              <WandSparkles size={17} className="shrink-0 text-fg" />
              <span className="flex min-w-0 flex-1 flex-col">
                <span className="truncate text-[13px] font-medium text-fg">{typed ? `Make “${typed}”` : kind === "music" ? "Make new music" : "Make a new sound"}</span>
                <span className="truncate text-[12px] text-muted">With ChatGPT or ElevenLabs</span>
              </span>
              <ChevronRight size={15} className="shrink-0 text-muted" />
            </button>
          </div>
        )}
      </div>
    </LockReason.Provider>
  );
}
