import { useEffect, useRef } from "react";
import { Check, Minus, Undo2 } from "lucide-react";
import type { ChatItem } from "../../lib/agent";
import { decideProposal, undoProposal } from "../../lib/teamWatch";
import { loadTeamStyle, teamOf, useTeams } from "../../lib/teams";
import type { TeamStyleChange } from "../../lib/types";
import { Button, LockReason } from "../ui";
import { valueName, valueText } from "../../lib/teamValues";

const headings = (changes: TeamStyleChange[]) => [...new Set(changes.map((c) => (c.after ?? c.before)?.name).filter(Boolean))].join(", ");

/** What an agent proposes for the team's style, in the chat that asked for it: nothing holds for others until it is accepted. */
export function ProposalCard({ item }: { item: Extract<ChatItem, { kind: "teamStyle" }> }) {
  const { proposal, decided, undone } = item;
  const { changes, team } = proposal;
  const busy = useRef(false);
  const box = useRef<HTMLDivElement>(null);
  const member = useTeams((s) => !!teamOf(s.view, team));
  const style = useTeams((s) => s.styles[team]);
  const known = !!style;
  useEffect(() => {
    if (member && !known && !decided) void loadTeamStyle(team);
  }, [member, known, decided, team]);
  const waiting = style?.proposals.find((w) => w.proposal.id === proposal.id);
  const act = async (run: () => Promise<void>) => {
    if (busy.current) return;
    busy.current = true;
    await run();
    busy.current = false;
    // The button pressed is gone; the keyboard goes on from what took its place.
    requestAnimationFrame(() => document.activeElement === document.body && box.current?.querySelector("button")?.focus({ preventScroll: true }));
  };
  const said = (c: TeamStyleChange, text: string) => (c.kind === "setting" ? `${valueName((c.after ?? c.before)!.name)}: ${valueText((c.after ?? c.before)!.name, text)}` : text);
  const look = "flex flex-col gap-2 rounded-[10px] border border-white/[.04] bg-white/[.04] p-3";
  // It is about the team's style, not the video, so an agent's run does not lock it.
  if (decided || (known && !waiting) || !member) {
    const accepted = decided === "accepted" && !undone;
    const title = accepted ? "In the team style" : undone ? "Taken back from the team style" : decided === "refused" ? "Only in this video" : member ? "Decided in Team home" : `You're no longer in ${item.name}`;
    return (
      <div data-team-proposal={undone ? "undone" : (decided ?? "elsewhere")} ref={box} className={look}>
        <div className="flex min-h-6 items-center gap-2">
          {accepted ? <Check size={15} className="shrink-0 text-ok" /> : undone ? <Undo2 size={15} className="shrink-0 text-muted" /> : <Minus size={15} className="shrink-0 text-muted" />}
          <span className="min-w-0 flex-1 text-[13px] font-semibold text-fg">{title}</span>
          {accepted && member && (
            <LockReason.Provider value={null}>
              <Button variant="plain" pill className="h-6 shrink-0 bg-white/[.07]! px-[9px]! text-[12px] font-medium hover:bg-white/[.12]!" title="Put the team's style back as it was" onClick={() => void act(() => undoProposal(proposal))}>
                Undo
              </Button>
            </LockReason.Provider>
          )}
        </div>
        {accepted && (
          <p className="pl-[23px] text-[12px] leading-[17px] text-muted [overflow-wrap:anywhere]">
            {changes.map((c) => (c.after ? said(c, c.after.text) : `Removed: ${said(c, c.before?.text ?? "")}`)).join(" ")} From now on the AI follows it for everyone.
          </p>
        )}
      </div>
    );
  }
  return (
    <div data-team-proposal="waiting" role="group" aria-label={`Change to the style of ${item.name}`} ref={box} className={look}>
      <span className="text-[12px] text-muted">
        Style of {item.name} · {headings(changes)}
      </span>
      {changes.map((c, i) => (
        <div key={i} className="flex flex-col gap-0.5 text-[13px] leading-[19px] [overflow-wrap:anywhere]">
          {c.before && <del className="text-muted">{said(c, c.before.text)}</del>}
          {c.after ? <ins className="font-semibold text-fg no-underline">{said(c, c.after.text)}</ins> : <span className="text-[12px] text-muted">Goes from the style</span>}
        </div>
      ))}
      {waiting?.outdated && <p className="text-[12px] text-muted">Somebody changed this in the team's style meanwhile, so it can't be accepted any more.</p>}
      <LockReason.Provider value={null}>
        <div className="mt-1 flex flex-wrap gap-2">
          <Button pill variant="primary" className="h-7 px-3 text-[12px]" disabled={!known || waiting?.outdated} disabledReason={waiting?.outdated ? "The team's style changed meanwhile" : undefined} onClick={() => void act(() => decideProposal(proposal, true))}>
            Accept for the team
          </Button>
          <Button pill className="h-7 px-3 text-[12px]" disabled={!known} title="Leave the team's style as it is" onClick={() => void act(() => decideProposal(proposal, false))}>
            Only this video
          </Button>
        </div>
      </LockReason.Provider>
    </div>
  );
}
