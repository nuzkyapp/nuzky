import { setAgentPointer, useAgentCursor } from "../../lib/agentCursor";
import { closeSettings } from "../../lib/settings";
import { openStyle, useStyle } from "../../lib/style";
import { Button, Switch } from "../ui";
import { AgentsSection } from "./AgentsSection";
import { ChatGptSection } from "./ChatGptSection";
import { ElevenLabsSection } from "./ElevenLabsSection";
import { LearnSwitch } from "./LearnSwitch";
import { Group, Item } from "./parts";

/** Settings › AI: the ChatGPT and ElevenLabs accounts, the agents outside Nuzky, and how Your style learns. */
export function AiPane() {
  const rules = useStyle((s) => (s.view ? s.view.own.length + s.view.rules.length : null));
  const suggestions = useStyle((s) => s.view?.suggestions.length ?? 0);
  const pointer = useAgentCursor((s) => s.enabled);
  return (
    <div className="flex flex-col gap-4">
      <section data-setting="chatgpt" aria-label="ChatGPT account" className="flex flex-col gap-2 rounded-[14px]">
        <h3 className="text-[12px] font-semibold text-muted">ChatGPT account</h3>
        <ChatGptSection />
      </section>
      <section data-setting="elevenlabs" aria-label="ElevenLabs account" className="flex flex-col gap-2 rounded-[14px]">
        <h3 className="text-[12px] font-semibold text-muted">ElevenLabs account</h3>
        <ElevenLabsSection />
      </section>
      <section data-setting="agents" aria-label="Agents outside Nuzky" className="flex flex-col gap-2 rounded-[14px]">
        <h3 className="text-[12px] font-semibold text-muted">Agents outside Nuzky</h3>
        <AgentsSection />
      </section>
      <Group title="While an agent edits" id="agent-pointer">
        <Item title="Show the agent's pointer" detail="A pointer with the agent's name acts out each change on the timeline">
          <Switch label="Show the agent's pointer" checked={pointer} onChange={setAgentPointer} />
        </Item>
      </Group>
      <Group title="Your style">
        <LearnSwitch />
        <Item
          title="Your style"
          detail={rules === null ? "The rules the AI follows when it edits" : `${rules === 1 ? "1 rule" : `${rules} rules`}${suggestions ? ` · ${suggestions === 1 ? "1 suggestion waits" : `${suggestions} suggestions wait`}` : ""}`}
        >
          <Button
            pill
            onClick={() => {
              closeSettings();
              openStyle();
            }}
          >
            Open Your style
          </Button>
        </Item>
      </Group>
    </div>
  );
}
