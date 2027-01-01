import { useState, type ReactNode } from "react";
import { AlertCircle, AlertTriangle, Check, CheckCircle2, ChevronRight, CircleStop, Clock, Loader2, Undo2, Users } from "lucide-react";
import { costOf, MODE_LINES, MODE_NAMES, MOST_AGENTS, AT_WORK, memberLine, type LooksItem, type Member, type MemberState, type TeamItem, type TeamMode } from "../../lib/agentTeam";
import { chooseCount, chooseTeamMode, stopMember, teamBlocked, useAgent, type ChatItem } from "../../lib/agent";
import { closeLooks, compareBlocked, goWith, lookKey, memberKey, openLooks, showLook, takeLook, teamShown, useLooks } from "../../lib/agentVersions";
import { useShortWindow } from "../../lib/layout";
import { undoRun, useEditor } from "../../lib/store";
import { Button, IconButton, LockReason, Segmented, tabIds, tabListKeys } from "../ui";
import { ChangeRow, Elapsed, Item, Menu, MenuItem, STEP_ROW, Steps } from "./AiPanel";
import { Markdown } from "./Markdown";

const COUNTS = Array.from({ length: MOST_AGENTS }, (_, i) => ({ id: i + 1, label: String(i + 1), title: i ? `${i + 1} agents` : "1 agent" }));

/** How many agents the next message goes to: one button beside the model, and a menu with how they work and what it costs. */
export function TeamMenu() {
  const count = useAgent((s) => s.agentCount);
  const mode = useAgent((s) => s.teamMode);
  const agent = useAgent((s) => s.agent);
  const thumbnail = useAgent((s) => s.thumbnail);
  const blocked = teamBlocked(agent) ?? (thumbnail ? "Make a thumbnail is one agent's work" : null);
  const agents = blocked ? 1 : count;
  if (blocked)
    return (
      <button type="button" aria-label="Agents: 1" aria-disabled title={blocked} data-team-menu className="flex h-7 shrink-0 cursor-not-allowed items-center gap-1 rounded-md px-1.5 text-[12px] text-fg opacity-40">
        <Users size={14} />
        <span className="tabular">1</span>
      </button>
    );
  return (
    <Menu
      label="Agents"
      up
      width="w-[268px]"
      row
      trigger={({ open, toggle, ref }) => (
        <button
          ref={ref}
          type="button"
          data-team-menu
          aria-haspopup="menu"
          aria-expanded={open}
          aria-label={`Agents: ${agents}${agents > 1 ? `, ${MODE_NAMES[mode]}` : ""}`}
          title={agents > 1 ? `${agents} agents, ${MODE_NAMES[mode].toLowerCase()}` : "Have several agents work on this message"}
          onClick={toggle}
          className={`flex h-7 shrink-0 items-center gap-1 rounded-md px-1.5 text-[12px] hover:bg-white/[.08] ${open ? "bg-white/[.08]" : ""} ${agents > 1 ? "font-medium text-accent" : "text-fg/85"}`}
        >
          <Users size={14} />
          <span className="tabular">{agents}</span>
        </button>
      )}
    >
      {() => (
        <>
          <p className="px-2 pb-1 pt-1.5 text-[12px] font-semibold text-muted">Agents</p>
          <div className="px-1.5 pb-1">
            <Segmented compact label="Agents" value={agents} options={COUNTS} onChange={chooseCount} />
          </div>
          {/* Always there, so the numbers stay under the pointer. */}
          <div className="mx-1.5 my-1 h-px bg-white/[.08]" />
          {(["split", "looks"] as TeamMode[]).map((m) => (
            <MenuItem key={m} tall checked={agents > 1 && m === mode} disabled={agents === 1} reason="Choose two or more agents first" onClick={() => chooseTeamMode(m)}>
              <span className="flex flex-col gap-0.5 py-1.5">
                <span>{MODE_NAMES[m]}</span>
                <span className="text-[12px] leading-[16px] text-muted">{MODE_LINES[m]}</span>
              </span>
            </MenuItem>
          ))}
          <p className="min-h-[38px] px-2 pb-1.5 pt-1 text-[12px] leading-[16px] text-fg/85" aria-live="polite">
            {agents > 1 ? `Uses ${costOf({ agents, mode })} as much of your Claude plan as one agent.` : "More agents use more of your Claude plan."}
          </p>
        </>
      )}
    </Menu>
  );
}

const ICON: Record<MemberState, ReactNode> = {
  working: <Loader2 size={13} className="shrink-0 animate-spin text-accent" />,
  waiting: <Clock size={13} className="shrink-0 text-muted" />,
  done: <Check size={13} className="shrink-0 text-ok" />,
  stopped: <CircleStop size={13} className="shrink-0 text-muted" />,
  interrupted: <CircleStop size={13} className="shrink-0 text-muted" />,
  limit: <AlertTriangle size={13} className="shrink-0 text-warn" />,
  failed: <AlertCircle size={13} className="shrink-0 text-danger" />,
};

interface Cell {
  id: string;
  name: string;
  icon: ReactNode;
  /** What it does now, or what sets it apart. */
  about: string;
  still: string | null | undefined;
}

/** What several agents make, side by side in the video's shape: a click, or ←/→ here, switches the preview and the timeline to it at the same moment. */
function Strip({ label, cells, value, onChange, panel }: { label: string; cells: Cell[]; value: string; onChange: (id: string) => void; panel?: string }) {
  const canvas = useEditor((s) => s.snap?.project.canvas);
  const ratio = canvas ? canvas.width / canvas.height : 9 / 16;
  const width = `min(100%, ${Math.round((useShortWindow() ? 92 : 168) * ratio)}px)`;
  return (
    <div role="tablist" aria-label={label} data-team-tabs onKeyDown={tabListKeys(cells.map((c) => c.id), value, onChange)} className="flex shrink-0 justify-center gap-2.5 border-b border-white/[.07] px-4 pt-3.5 pb-2">
      {cells.map((c) => {
        const on = c.id === value;
        return (
          <button
            key={c.id}
            type="button"
            role="tab"
            id={tabIds(label, c.id).tab}
            data-tab={c.id}
            aria-selected={on}
            aria-controls={on ? panel : undefined}
            aria-label={`${c.name}: ${c.about}`}
            title={`${c.name}: ${c.about}`}
            tabIndex={on ? 0 : -1}
            onClick={() => onChange(c.id)}
            className={`group flex min-w-0 flex-1 flex-col items-center gap-1.5 rounded-md text-[12px] font-medium transition-colors duration-[120ms] ease-out focus-visible:outline-offset-4 ${on ? "text-fg" : "text-muted hover:text-fg"}`}
          >
            <span className={`block bg-stage outline ${on ? "outline-2 outline-offset-2 outline-accent" : "outline-1 outline-white/10 group-hover:outline-white/30"}`} style={{ width, aspectRatio: ratio }}>
              {c.still ? <img src={c.still} alt="" draggable={false} className="h-full w-full" /> : c.still === undefined && <span className="skeleton block h-full w-full opacity-60" />}
            </span>
            {/* More than three leave a name no room beside its icon. */}
            <span className={`flex max-w-full items-center gap-1 ${cells.length > 3 ? "flex-col text-[11px]" : "h-6"}`}>
              {c.icon}
              <span className="max-w-full truncate">{c.name}</span>
            </span>
          </button>
        );
      })}
    </div>
  );
}

/** The agents at work: each has a tab with a frame of what it has made so far and its own conversation. */
export function TeamTabs({ team }: { team: TeamItem }) {
  const member = useAgent((s) => s.member);
  const stills = useLooks((s) => s.stills);
  const cells = team.members.map((m, i) => ({ id: String(i), name: m.name, icon: ICON[m.state], about: memberLine(m), still: stills[memberKey(i)] }));
  return <Strip label="Agents" cells={cells} value={String(member)} onChange={(id) => useAgent.setState({ member: Number(id) })} panel={tabIds("Agents", String(member)).panel} />;
}

/** The versions being compared. */
export function LooksTabs() {
  const { looks, stills } = useLooks();
  const version = useEditor((s) => s.comparing?.version);
  const cells = looks.map((l) => ({
    id: String(l.version),
    name: l.name,
    icon: l.finished ? null : ICON.stopped,
    about: l.finished ? l.about : `${l.about}. Not finished`,
    still: stills[lookKey(l.version)],
  }));
  return <Strip label="Versions" cells={cells} value={String(version)} onChange={(id) => void showLook(Number(id))} />;
}

/** Under the conversation: going with the agent on show before all are done, and using the version on show once they are. */
export function VersionActions() {
  const comparing = useEditor((s) => s.comparing);
  const { looks, using } = useLooks();
  const look = looks.find((l) => l.version === comparing?.version);
  const team = useAgent((s) => (s.status === "working" ? teamShown(s.items, true, false) : null));
  const index = useAgent((s) => s.member);
  const going = useAgent((s) => s.goingWith);
  if (look)
    return (
      <LockReason.Provider value={null}>
        <div data-version-actions className="flex shrink-0 flex-col gap-2 px-3 pt-2 pb-2.5">
          <p className="line-clamp-2 px-1 text-[12px] leading-[17px] text-muted">{look.finished ? look.about : `${look.about}. Not finished.`}</p>
          <div className="flex gap-2">
            <Button variant="ghost" className="shrink-0 px-2.5 text-[12px]" title="Keep the project as it is (Esc). The versions stay in the chat." onClick={closeLooks}>
              Keep as it was
            </Button>
            <Button variant="primary" pill disabled={using} title="Put this version in the project. The others stay in the chat." onClick={() => void takeLook()} className="min-w-0 flex-1">
              <span className="truncate">Use {look.name}</span>
            </Button>
          </div>
        </div>
      </LockReason.Provider>
    );
  const member = team?.mode === "looks" ? team.members[index] : null;
  if (!team || !member) return null;
  const chosen = going && team.members[going.member];
  return (
    <LockReason.Provider value={null}>
      <div data-version-actions className="flex h-[74px] shrink-0 flex-col justify-end gap-1.5 px-3 pb-2.5">
        <p role="status" className={`px-1 text-[12px] leading-[17px] ${chosen ? "text-fg/90" : "text-center text-muted"}`}>
          {chosen ? `${chosen.name} goes into your project when it is done.` : AT_WORK.has(member.state) ? "The other agents stop, and this one finishes." : "The other agents stop, and this goes in as it is."}
        </p>
        {!chosen && (
          <Button variant={member.changes ? "primary" : "secondary"} pill title={`The other agents stop, and ${member.name} goes into the project when it is done. What the others did so far stays in the chat.`} onClick={() => goWith(index)} className="w-full">
            <span className="truncate">Go with {member.name}</span>
          </Button>
        )}
      </div>
    </LockReason.Provider>
  );
}

function MemberItems({ member, collapsed }: { member: Member; collapsed: boolean }) {
  return (
    <>
      {member.items.map((it, i) =>
        it.kind === "steps" ? (
          <Steps key={i} steps={it.steps} collapsed={collapsed || member.items.slice(i + 1).some((x) => x.kind === "agent")} />
        ) : (
          <div key={i} className="max-w-full select-text break-words leading-[20px] text-fg/90">
            <Markdown text={it.text} />
          </div>
        ),
      )}
      {member.message && <p className="select-text break-words text-[12px] leading-[17px] text-muted">{member.message}</p>}
    </>
  );
}

/** The conversation of the agent whose tab is open, while it works, with a Stop of its own. */
export function MemberView({ team }: { team: TeamItem }) {
  const index = useAgent((s) => s.member);
  const stopping = useAgent((s) => s.status === "stopping");
  const member = team.members[index] ?? team.members[0];
  const at = team.members.indexOf(member);
  const working = AT_WORK.has(member.state);
  const last = member.items.at(-1);
  // A step's own spinner right above it is enough.
  const stepRunning = last?.kind === "steps" && last.steps.at(-1)?.status === "running";
  return (
    <div role="tabpanel" id={tabIds("Agents", String(at)).panel} aria-labelledby={tabIds("Agents", String(at)).tab} className="flex flex-col gap-2">
      <div className="flex items-center gap-2 border-t border-white/[.07] pt-2">
        <h3 className="min-w-0 flex-1 truncate text-[13px] font-semibold text-fg" title={member.task}>
          <span className="tabular font-normal text-muted">{at + 1} · </span>
          {member.name}
        </h3>
        {working && !stopping && (
          <IconButton label={`Stop ${member.name}. What it did so far stays, and the others go on.`} className="h-7 w-7" onClick={() => stopMember(at)}>
            <CircleStop size={14} />
          </IconButton>
        )}
      </div>
      <MemberItems member={member} collapsed={false} />
      <div className={`${STEP_ROW} text-[12px]`}>
        {member.state === "working" && stepRunning ? <span /> : ICON[member.state]}
        <span role="status" className="col-span-1 text-fg">
          {stopping && working ? "Stopping…" : member.state === "working" ? "Working" : memberLine(member)}
        </span>
        <span className="tabular text-right text-muted">{working && !stopping && <Elapsed />}</span>
      </div>
    </div>
  );
}

/** What the first agent made for all, as one row while they work, which opens it. */
export function SharedPart({ items }: { items: ChatItem[] }) {
  const [open, setOpen] = useState(false);
  return (
    <div className="flex flex-col gap-2">
      <FoldRow icon={ICON.done} label="Shared by all agents" open={open} onToggle={() => setOpen(!open)} />
      {open && items.map((item, i) => <Item key={i} item={item} collapsed past last={false} />)}
    </div>
  );
}

function FoldRow({ icon, label, note, open, onToggle }: { icon: ReactNode; label: string; note?: string; open: boolean; onToggle: () => void }) {
  return (
    <button type="button" aria-expanded={open} onClick={onToggle} className="-mx-1 flex min-h-7 items-center gap-1.5 rounded-md px-1 text-left text-[12px] hover:bg-white/[.06]">
      {icon}
      <span className="min-w-0 flex-1 truncate text-fg/90">{label}</span>
      {note && <span className="shrink-0 text-muted">{note}</span>}
      <ChevronRight size={14} className={`shrink-0 text-muted transition-transform duration-[120ms] ${open ? "rotate-90" : ""}`} />
    </button>
  );
}

const ENDED: Partial<Record<MemberState, string>> = { limit: "Usage limit", failed: "Error", stopped: "Stopped", interrupted: "Interrupted" };

/** The agents once they are done: one row, which opens a row each, which opens what it did. One that did not finish shows at once. */
export function TeamDone({ team }: { team: TeamItem }) {
  const [open, setOpen] = useState<number | null>(null);
  const cut = team.members.filter((m) => m.state !== "done").length;
  const [all, setAll] = useState(false);
  if (!all)
    return <FoldRow icon={cut ? ICON.limit : ICON.done} label={`${team.members.length} agents`} note={cut ? `${cut} did not finish` : undefined} open={false} onToggle={() => setAll(true)} />;
  return (
    <ul className="flex flex-col" aria-label="Agents">
      {team.members.map((m, i) => (
        <li key={i} className="flex flex-col gap-1.5">
          <FoldRow icon={ICON[m.state]} label={m.name} note={ENDED[m.state]} open={open === i} onToggle={() => setOpen(open === i ? null : i)} />
          {open === i && (
            <div className="mb-2 ml-[19px] flex flex-col gap-2">
              <MemberItems member={m} collapsed />
            </div>
          )}
        </li>
      ))}
    </ul>
  );
}

/** The versions the agents made: Compare before one is in the project; after, what it changed, its Undo and the others. */
export function LooksCard({ item, past }: { item: LooksItem; past: boolean }) {
  const locked = useEditor((s) => !!s.aiRun || s.comparing !== null);
  useAgent((s) => s.status);
  const blocked = compareBlocked();
  const { looks } = item;
  // Compared, they are the tabs over the conversation already.
  const open = useEditor((e) => looks.some((l) => l.version === e.comparing?.version));
  const used = item.used?.undone ? null : item.used;
  const newest = useEditor((s) => !!used?.runId && s.snap?.undoRun === used.runId);
  const chosen = looks.find((l) => l.version === used?.version);
  const compare = (primary: boolean) => (
    <Button
      variant={primary && !past ? "primary" : "secondary"}
      className="h-7 shrink-0 px-2.5 text-[12px]"
      disabled={!!blocked}
      disabledReason={blocked ?? undefined}
      title="Play them in the preview and switch between them"
      onClick={() => void openLooks(looks, used?.version)}
    >
      {looks.length === 1 ? "Watch" : "Compare"}
    </Button>
  );
  return (
    <div data-looks-card className="flex flex-col gap-1.5 rounded-[10px] bg-raised p-3">
      <div className="flex items-center gap-2">
        <CheckCircle2 size={16} className="shrink-0 text-ok" />
        <span className="min-w-0 flex-1 truncate text-[13px] font-semibold text-fg" title={chosen?.name}>
          {chosen ? chosen.name : looks.length === 1 ? "1 version is ready" : `${looks.length} versions are ready`}
        </span>
        {chosen && used?.runId && !past && (
          <Button
            className="h-7 shrink-0 px-2.5 text-[12px]"
            disabled={locked || !newest}
            disabledReason={locked ? "Finish what is open first" : "Later changes are on top of this. Undo them first."}
            title="Undo everything the AI did for this message"
            onClick={() => undoRun(used.runId!)}
          >
            <Undo2 size={13} /> Undo
          </Button>
        )}
      </div>
      {chosen ? (
        !!used?.changes?.length && (
          <ul className="-mx-1.5 flex flex-col" aria-label="What changed">
            {used.changes.map((c, i) => (
              <ChangeRow key={i} change={c} undone={false} past={past} />
            ))}
          </ul>
        )
      ) : (
        <ul className="flex flex-col gap-1 pl-6 text-[12px] leading-[17px] text-fg/90">
          {looks.map((l) => (
            <li key={l.version}>
              {l.name}
              <span className="text-muted">{[l.about, !l.finished && "not finished"].filter(Boolean).map((t) => ` · ${t}`)}</span>
            </li>
          ))}
        </ul>
      )}
      <div className="mt-0.5 flex items-center gap-2 pl-6">
        {chosen && looks.length > 1 && <span className="min-w-0 flex-1 text-[12px] leading-[16px] text-muted">{looks.length === 2 ? "The other one is still here" : `The other ${looks.length - 1} are still here`}</span>}
        {(!chosen || looks.length > 1) && !open && compare(!chosen)}
      </div>
    </div>
  );
}
