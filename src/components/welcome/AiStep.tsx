import { useEffect, useRef, useState, type ReactNode } from "react";
import { AlertTriangle, Check, Loader2 } from "lucide-react";
import { useAgent, chooseAgent, loadAgents, type AgentId } from "../../lib/agent";
import { api, errorText, plainError, type WebPage } from "../../lib/api";
import { cancelSignIn, check as checkChatGpt, planReady, signIn, useChatGpt } from "../../lib/chatgpt";
import { useSetup } from "../../lib/setup";
import { useEditor } from "../../lib/store";
import { MAC, ON_THIS_COMPUTER } from "../../lib/system";
import type { AgentKind, AgentStatus } from "../../lib/types";
import { useWelcome, type WelcomeAi } from "../../lib/welcome";
import { KIND_AGENT } from "../ai/AgentMark";
import { AGENTS, AGENT_NAME, AskGemini, Command, ConnectRows, GUIDE, INSTALL, PASTE, RETURN, SIGN_IN, TERMINAL, useAgents, type Run } from "../setup/agentConnect";
import { BrowserFailed, openWebPage } from "../WebPage";
import { Big, Question, answerKeys, chosenRow, idleRow } from "./parts";
import { VoiceDemo } from "./VoiceDemo";
import type { StepProps } from "./Welcome";

/** "2.1" out of "2.1.357", as a person names a version. */
const short = (version: string | null | undefined) => version?.match(/\d+(\.\d+)?/)?.[0];
const here = (version: string | null | undefined) => (short(version) ? `Version ${short(version)} ${ON_THIS_COMPUTER}` : `Installed ${ON_THIS_COMPUTER}`);

/** From the first line of the question to the last button standing. */
const QUESTION_STANDS_MS = 700;

type Help = { agent: AgentKind | "opencode" };

/** Who edits with the person: an agent on this computer, ChatGPT or nobody. The agents are the ones Nuzky really finds, connected as in Get set up. */
export function AiStep({ l, next, back, delay }: StepProps) {
  const [picked, setPicked] = useState<WelcomeAi | null>(null);
  /** The person chose, so the answer is theirs and not the one shown as present. */
  const chose = useRef(false);
  const choose = (ai: WelcomeAi) => {
    chose.current = true;
    setPicked(ai);
  };
  const [help, setHelp] = useState<Help | null>(null);
  const asked = useRef<AgentKind | null>(null);
  const { status, runs, looking, error, now, look, connect } = useAgents((agent) => {
    useSetup.getState().finishStep("ai");
    if (asked.current === agent) {
      asked.current = null;
      choose(KIND_AGENT[agent]);
      if (agent !== "antigravity") setHelp(null);
    }
  });
  const openCode = useAgent((s) => s.agents?.find((a) => a.id === "opencode"));
  const listed = useAgent((s) => s.agents !== null || s.agentsError !== null);
  const chatGpt = useChatGpt((s) => s.status);
  const signingIn = useChatGpt((s) => s.action === "signingIn");
  const chatGptError = useChatGpt((s) => s.error);
  const plan = !!planReady(chatGpt);
  useEffect(() => {
    void loadAgents();
    void checkChatGpt(false);
  }, []);

  const connected = (agent: AgentKind) => runs[agent]?.phase === "connected";
  const known = AGENTS.every((a) => status[a]) && listed && !AGENTS.some((a) => runs[a]?.phase === "checking" && !runs[a]?.fresh);
  /** The agent cannot take a message in the AI panel, as far as Nuzky knows by now. */
  const ruledOut = (id: AgentId) => {
    if (id === "chatgpt") return chatGpt !== null && !plan;
    if (id === "opencode") return listed && !openCode?.path;
    const found = status[AGENTS.find((a) => KIND_AGENT[a] === id)!];
    return !!found && (!found.installed || found.signedIn === "signedOut");
  };
  const present = (): WelcomeAi => {
    const working: AgentId[] = [...AGENTS.filter(connected).map((a) => KIND_AGENT[a] as AgentId), ...(plan ? (["chatgpt"] as const) : [])];
    const saved = useWelcome.getState().ai;
    if (saved === "me" || (saved === "opencode" && openCode?.path) || (saved && working.includes(saved))) return saved;
    const panel = useAgent.getState().agent;
    if (useWelcome.getState().veteran && !ruledOut(panel)) return panel;
    return working.includes(panel) ? panel : (working[0] ?? "me");
  };
  const presentNow = useRef(present);
  presentNow.current = present;
  useEffect(() => {
    if (known) setPicked((p) => p ?? presentNow.current());
  }, [known]);
  const wasSigningIn = useRef(false);
  useEffect(() => {
    if (wasSigningIn.current && plan) choose("chatgpt");
    wasSigningIn.current = signingIn;
  }, [signingIn, plan]);

  const lookNow = useRef(look);
  lookNow.current = look;
  useEffect(() => {
    const again = () => {
      void lookNow.current();
      void loadAgents();
    };
    window.addEventListener("focus", again);
    return () => window.removeEventListener("focus", again);
  }, []);

  const connectNow = (agent: AgentKind) => {
    asked.current = agent;
    void connect(agent, true);
  };
  const nothingHere = known && !AGENTS.some((a) => status[a]?.installed) && !openCode?.path;
  const busy = AGENTS.find((a) => runs[a]?.phase === "writing" || runs[a]?.phase === "checking");

  const go = () => {
    const ai = picked ?? presentNow.current();
    useWelcome.setState({ ai });
    const panel = useAgent.getState().agent;
    if (ai !== "me" && ai !== panel && (chose.current || !useWelcome.getState().veteran || ruledOut(panel))) chooseAgent(ai);
    next();
  };

  const answer = (answer: RowProps) => <AnswerRow key={answer.id} {...answer} on={picked === answer.id} first={picked === null && answer.id === "claude"} />;

  const row = (agent: AgentKind) => {
    const s = status[agent];
    const run = runs[agent];
    const name = AGENT_NAME[agent];
    const id = KIND_AGENT[agent] as AgentId;
    const helpWith = () => setHelp({ agent });
    if (!s) return answer({ id, name, detail: "Looking for it…" });
    if (s.connection.state === "hidden") return answer({ id, name, detail: "Flatpak keeps it from Nuzky", pick: helpWith, action: { label: "How to connect", run: helpWith } });
    if (!s.installed)
      return (
        answer({ id, name, detail: agent === "antigravity" && !nothingHere ? `Through Google's Antigravity CLI, not ${MAC ? ON_THIS_COMPUTER : "installed"}` : `Not ${ON_THIS_COMPUTER}`, pick: helpWith, action: { label: "How to install", run: helpWith } })
      );
    if (s.signedIn === "signedOut") return answer({ id, name, detail: "Installed, not signed in", pick: helpWith, action: { label: "Sign in", run: helpWith } });
    const detail = `${here(s.version)}${s.signedIn === "signedIn" ? ", signed in" : ""}`;
    if (run?.phase === "connected") return answer({ id, name, detail, pick: () => choose(id), state: "Connected" });
    if (run?.phase === "writing" || run?.phase === "checking") return answer({ id, name, detail, state: "Connecting…", busy: true });
    if (s.connection.state === "unreadable") return answer({ id, name, detail: "Its settings can't be read", pick: helpWith, action: { label: "What to do", run: helpWith } });
    if (run?.phase === "failed") return answer({ id, name, detail: "Couldn't connect", warn: true, pick: helpWith, action: { label: "See why", run: helpWith } });
    if (picked === id) return answer({ id, name, detail, pick: () => choose(id), state: "In use" });
    const wait = busy ? `Wait for the check of ${AGENT_NAME[busy]}` : undefined;
    return answer({ id, name, detail, pick: () => !wait && connectNow(agent), action: { label: "Connect", run: () => connectNow(agent), wait } });
  };

  if (help)
    return (
      <AgentHelp
        l={l}
        agent={help.agent}
        status={help.agent === "opencode" ? undefined : status[help.agent]}
        run={help.agent === "opencode" ? undefined : runs[help.agent]}
        openCode={!!openCode?.path}
        now={now}
        looking={looking}
        look={() => {
          void look();
          void loadAgents();
        }}
        connect={() => help.agent !== "opencode" && connectNow(help.agent)}
        close={() => setHelp(null)}
      />
    );

  return (
    <>
      <Question title="Who should cut with you?" compact={l.compact}>
        {picked === "me" ? "Cutting, captions, music and export all work without AI." : "The AI edits on the same timeline as you. One Undo takes a whole edit back."}
      </Question>
      <div className="flex flex-col gap-3">
        <div role="radiogroup" aria-labelledby="welcome-question" onKeyDown={answerKeys} className="flex flex-col gap-0.5">
          {AGENTS.map(row)}
          {answer(
            openCode?.path
              ? { id: "opencode", name: "OpenCode", detail: `${here(openCode.version)}, in the AI panel`, pick: () => choose("opencode"), ...(picked === "opencode" ? { state: "In use" } : { action: { label: "Use", run: () => choose("opencode") } }) }
              : listed
                ? { id: "opencode", name: "OpenCode", detail: `Not ${ON_THIS_COMPUTER}`, pick: () => setHelp({ agent: "opencode" }), action: { label: "How to install", run: () => setHelp({ agent: "opencode" }) } }
                : { id: "opencode", name: "OpenCode", detail: "Looking for it…" },
          )}
          {answer(
            plan
              ? { id: "chatgpt", name: "ChatGPT", detail: "Your ChatGPT plan, signed in", pick: () => choose("chatgpt"), state: "Connected" }
              : signingIn
                ? { id: "chatgpt", name: "ChatGPT", detail: "Continue in your browser…", action: { label: "Cancel", run: cancelSignIn } }
                : {
                    id: "chatgpt",
                    name: "ChatGPT",
                    detail: chatGpt?.state === "signedIn" ? "Signed in, but Nuzky may not use your plan yet" : "Your ChatGPT plan, nothing to install",
                    pick: () => void signIn(),
                    action: { label: "Sign in", run: () => void signIn() },
                  },
          )}
          {answer({ id: "me", name: "Just me", detail: "No AI. You can add one any time", pick: () => choose("me"), state: picked === "me" ? "" : undefined })}
        </div>
        {(error || chatGptError) && (
          <p role="alert" className="flex items-start gap-1.5 text-[13px] leading-[18px] text-fg">
            <AlertTriangle size={15} className="mt-px shrink-0 text-warn" />
            {error ? `Could not look for the agents: ${plainError(error)}` : chatGptError}
          </p>
        )}
      </div>
      {l.roomy && <VoiceDemo alone={picked === "me"} ready={picked !== null} inPlaceMs={delay + QUESTION_STANDS_MS} />}
      <div data-in className="flex gap-2.5">
        <Big variant="primary" data-continue onClick={go}>
          Continue
        </Big>
        <Big onClick={back}>Back</Big>
      </div>
    </>
  );
}

type RowProps = {
  id: WelcomeAi;
  name: string;
  detail: string;
  pick?: () => void;
  action?: { label: string; run: () => void; wait?: string };
  /** What stands in place of the button; empty, only the check of the chosen row. */
  state?: string;
  busy?: boolean;
  warn?: boolean;
};

function AnswerRow({ id, name, detail, on, first, pick, action, state, busy, warn }: RowProps & { on: boolean; first: boolean }) {
  return (
    <div data-in data-ai={id} className={`relative flex h-[46px] items-center rounded-[12px] pr-4 ${on ? chosenRow : pick ? idleRow : ""}`}>
      <button type="button" role="radio" aria-checked={on} aria-disabled={!pick || undefined} tabIndex={on || first ? 0 : -1} onClick={pick} className="flex h-full min-w-0 flex-1 items-center rounded-[12px] pl-4 text-left">
        <span className={`w-[120px] shrink-0 text-[18px] font-semibold tracking-[-.36px] whitespace-nowrap ${on ? "text-white" : "text-[#c9c9cf]"}`}>{name}</span>
        <span className={`flex min-w-0 items-center gap-1.5 text-[13px] ${on ? "text-[#c9c9cf]" : "text-muted"}`}>
          {warn && <AlertTriangle size={14} className="shrink-0 text-warn" />}
          <span className="truncate">{detail}</span>
        </span>
      </button>
      {state !== undefined && (
        <span className="flex shrink-0 items-center gap-1.5 pl-3 text-[14px] font-semibold text-fg">
          {busy ? <Loader2 size={16} className="animate-spin text-accent" /> : <Check size={16} strokeWidth={2.2} className={state ? "text-ok" : "text-accent"} />}
          {state}
        </span>
      )}
      {action && (
        <Big small disabled={!!action.wait} disabledReason={action.wait} onClick={action.run} className="ml-3 h-[30px]! shrink-0">
          {action.label}
        </Big>
      )}
    </div>
  );
}

const OPEN_TERMINAL = MAC ? "Open Terminal (press ⌘ Space, type Terminal and press Return)" : `Open ${TERMINAL}`;
const OPENCODE_INSTALL = ["curl -fsSL", "https://opencode.ai/v2/install", "| bash"];

/** How to get one agent going, in place of the list: the command to install it or to sign in, or why it could not connect. It goes back by itself once the agent is there. */
function AgentHelp({
  l,
  agent,
  status,
  run,
  openCode,
  now,
  looking,
  look,
  connect,
  close,
}: {
  l: StepProps["l"];
  agent: AgentKind | "opencode";
  status?: AgentStatus;
  run?: Run;
  openCode: boolean;
  now: number;
  looking: boolean;
  look: () => void;
  connect: () => void;
  close: () => void;
}) {
  const [browserFailed, setBrowserFailed] = useState<string | null>(null);
  const kind = agent === "opencode" ? null : agent;
  const name = kind ? AGENT_NAME[kind] : "OpenCode";
  const failed = run?.phase === "failed";
  const byHand = status?.connection.state === "hidden" ? status.connection.byHand : null;
  const unreadable = status?.connection.state === "unreadable" && !run;
  const installed = kind ? !!status?.installed : openCode;
  const signedOut = installed && status?.signedIn === "signedOut";
  const geminiReady = kind === "antigravity" && run?.phase === "connected";
  const ready = installed && !signedOut && !failed && !byHand && !unreadable && !geminiReady && !run;
  const closeNow = useRef(close);
  closeNow.current = close;
  useEffect(() => {
    if (ready) closeNow.current();
  }, [ready]);
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => box.current?.querySelector<HTMLElement>("button")?.focus(), []);

  let title = `Install ${name}`;
  let body: ReactNode;
  const paste = `${OPEN_TERMINAL}, ${PASTE} and press ${RETURN}.`;
  if (failed && kind) {
    title = `${name} couldn't connect`;
    body = <ConnectRows agent={kind} name={name} run={run} now={now} />;
  } else if (geminiReady) {
    title = "Gemini is connected";
    body = <AskGemini agy={status?.path ?? "agy"} fresh={!!run?.fresh} />;
  } else if (byHand) {
    title = `Connect ${name}`;
    const copied = () =>
      api.setAgentAccess(true, true).then(
        () => useSetup.getState().finishStep("ai"),
        (e) => useEditor.getState().toast({ kind: "error", text: errorText(e) }),
      );
    body = (
      <>
        <p>Flatpak hides {name} from Nuzky, so connect it from a terminal: {PASTE}, press {RETURN}, then restart it.</p>
        <Command parts={byHand.split(" ")} onCopied={() => void copied()} />
      </>
    );
  } else if (unreadable) {
    title = `${name}'s settings can't be read`;
    body = (
      <p>
        Nuzky leaves {status?.connection.path} alone. Fix it, then press Check again.
      </p>
    );
  } else if (signedOut && kind) {
    title = `Sign in to ${name}`;
    body = (
      <>
        <p>{paste} Follow its steps, then come back here.</p>
        <Command parts={SIGN_IN[kind] ?? []} />
      </>
    );
  } else {
    const guide: WebPage = kind ? GUIDE[kind] : "openCodeSetup";
    const command = kind ? INSTALL[kind] : MAC || TERMINAL !== "PowerShell" ? OPENCODE_INSTALL : ["npm install -g", "@opencode/cli"];
    body = (
      <>
        <p>
          {kind === "antigravity" ? "Gemini runs in Google's Antigravity CLI. " : ""}
          {paste} Then come back here.
        </p>
        <Command parts={command} />
        <button type="button" onClick={() => openWebPage(guide, setBrowserFailed)} className="mt-3 text-[13px] font-medium text-accent hover:underline">
          Open the install guide
        </button>
        {browserFailed && <BrowserFailed url={browserFailed} />}
      </>
    );
  }
  return (
    <>
      <Question title={title} compact={l.compact} />
      <div ref={box} data-help onKeyDown={(e) => e.key === "Escape" && (e.stopPropagation(), close())} className="flex flex-col gap-7">
        <div data-in className="text-[15px] leading-[1.5] text-muted [&_code]:text-[13px] [&_p+div]:mt-3">
          {body}
        </div>
        <div data-in className="flex gap-2.5">
          {failed ? (
            <Big variant="primary" onClick={connect}>
              Try again
            </Big>
          ) : geminiReady ? null : (
            <Big variant="primary" disabled={looking} disabledReason="Looking for it…" onClick={look}>
              Check again
            </Big>
          )}
          <Big variant={geminiReady ? "primary" : undefined} onClick={close}>
            {geminiReady ? "Done" : "Back to the list"}
          </Big>
        </div>
      </div>
    </>
  );
}
