import { saveChat, useAgent, type ChatItem } from "./agent";
import { api } from "./api";
import { silentClips } from "./songs";
import { closeSource } from "./source";
import { currentEpoch, showError, toast, useEditor } from "./store";
import { stored } from "./stored";
import { switchVideo, videoTeam } from "./teamVideo";
import { changeTeamStyle, confirmProposal, ended, loadTeamItems, loadTeamStyle, openTeamHome, refuseProposal, useTeams } from "./teams";
import type { TeamStyleAction, TeamStyleProposal } from "./types";

type ProposalItem = Extract<ChatItem, { kind: "teamStyle" }>;

/** What agents proposed before Nuzky started waits in Team home alone. */
const started = Date.now();
/** Proposals and teams left the person was told of already. */
const told = new Set<string>();

/** The last turn of the panel's agent, whose proposal may be heard of only after it ended. */
let turn = { from: Infinity, to: Infinity };
useAgent.subscribe((s, before) => {
  if (before.status === "idle" && s.status !== "idle") turn = { from: Date.now(), to: Infinity };
  else if (before.status !== "idle" && s.status === "idle") turn = { ...turn, to: Date.now() };
});

const setItem = (id: string, change: Partial<ProposalItem>) => {
  const { chat, items } = useAgent.getState();
  const next = items.map((it) => (it.kind === "teamStyle" && it.proposal.id === id ? { ...it, ...change } : it));
  useAgent.setState({ items: next });
  if (chat) void saveChat(chat, next);
};

/** What an agent proposes for the team's style shows in the chat that asked for it, else as a message that leads to Team home. */
function showProposals() {
  const team = videoTeam();
  const { snap } = useEditor.getState();
  if (!team || !snap) return;
  const { proposals } = useTeams.getState().styles[team.team.id] ?? { proposals: [] };
  for (const { proposal } of proposals) {
    const { chat, items } = useAgent.getState();
    const at = Date.parse(proposal.at);
    if (proposal.project !== snap.project.name || at < started || told.has(proposal.at)) continue;
    told.add(proposal.at);
    if (at >= turn.from && at <= turn.to) {
      // Proposed again, its card moves here from where it waited.
      const next: ChatItem[] = [...items.filter((it) => it.kind !== "teamStyle" || it.decided || it.proposal.id !== proposal.id), { kind: "teamStyle", name: team.team.name, proposal, decided: null }];
      useAgent.setState({ items: next });
      if (chat) void saveChat(chat, next);
    } else toast({ kind: "info", sticky: true, text: ended(`AI suggests a change to the style of ${team.team.name}`), action: { label: "See it", run: () => openTeamHome(team.team.id, "style") } });
  }
}

/** Takes the change into the team's style for everyone, or leaves the style as it is. */
export async function decideProposal(proposal: TeamStyleProposal, accept: boolean) {
  try {
    await (accept ? confirmProposal : refuseProposal)(proposal.team, proposal.id);
    setItem(proposal.id, { decided: accept ? "accepted" : "refused" });
  } catch (e) {
    showError(e);
    void loadTeamStyle(proposal.team);
  }
}

/** Puts the team's style back as it was before an accepted change, while it still says what that change made it say. */
export async function undoProposal(proposal: TeamStyleProposal) {
  const { team } = proposal;
  try {
    await loadTeamStyle(team);
    const style = useTeams.getState().styles[team];
    const steps = proposal.changes.map(({ kind, itemId, before, after }): TeamStyleAction | null => {
      if (!after) return itemId ? { type: "restore", id: itemId } : null;
      const rule = style?.rules.find((rule) => (!itemId || rule.id === itemId) && rule.heading === after.name && rule.text === after.text);
      const value = style?.values.find((value) => value.name === after.name && value.value === after.text);
      const now = kind === "rule" ? rule : value;
      if (!now) throw new Error("STYLE_CHANGED: The team's style changed since. Change it in Team home.");
      if (!before) return { type: "delete", id: now.id };
      return kind === "rule" ? { type: "changeRule", id: now.id, was: after.text, heading: before.name, text: before.text } : { type: "setValue", name: before.name, value: before.text };
    });
    for (const step of steps) if (step) await changeTeamStyle(team, step);
    setItem(proposal.id, { undone: true });
  } catch (e) {
    showError(e);
  }
}

const FONTS = "nuzky.teamFontsTold";

/** Says once which fonts of the video this computer keeps in its own version, as they may look a little different here. */
async function tellFonts() {
  const team = videoTeam();
  const epoch = currentEpoch();
  if (!team || !epoch) return;
  const families = await api.otherFontVersions(epoch).catch(() => []);
  if (currentEpoch() !== epoch) return;
  useEditor.setState({ otherFonts: families });
  const before = stored<string[]>(FONTS) ?? [];
  const fresh = families.filter((family) => !before.includes(`${team.team.id} ${family}`));
  if (fresh.length === 0) return;
  localStorage.setItem(FONTS, JSON.stringify([...before, ...fresh.map((family) => `${team.team.id} ${family}`)].slice(-200)));
  toast({ kind: "info", text: `This computer has its own version of ${fresh.join(" and ")}.`, detail: ended(`Nuzky keeps it, so text may look a little different here than for others in ${team.team.name}`) });
}

/** The songs of the video that are silent here, by their clips; the export says so before it starts. */
export function showSilent() {
  const { snap, seek, select } = useEditor.getState();
  const [first] = snap ? silentClips(snap.project) : [];
  if (!first) return;
  closeSource();
  seek(first.clip.startUs);
  select([first.clip.id]);
}

function tellLeft() {
  const { left } = useTeams.getState();
  const { snap, view } = useEditor.getState();
  const team = left.find(({ id }) => id === snap?.project.team?.id);
  // The window hears of the team left before its list of teams changes.
  if (!team || videoTeam() || told.has(team.id) || view !== "editor") return;
  told.add(team.id);
  toast({
    kind: "info",
    sticky: true,
    text: ended(`You're no longer in ${team.name}`),
    detail: "This video still opens and exports. From now on the AI follows your own style in it.",
    action: { label: "Make it personal", valid: () => useEditor.getState().snap?.project.team?.id === team.id && !videoTeam(), run: () => void switchVideo(null) },
  });
}

let watched = "";
/** Reads what the open video's team shares and how it edits, once per video and team. */
function follow() {
  const team = videoTeam();
  const now = team ? `${currentEpoch()} ${team.team.id}` : "";
  if (now === watched) return;
  watched = now;
  useEditor.setState({ otherFonts: [] });
  if (!team) return;
  void loadTeamItems(team.team.id);
  void loadTeamStyle(team.team.id);
  void tellFonts();
}

/** Every family the project's text is set in, as one string that changes only with them. */
const families = () =>
  [...new Set(useEditor.getState().snap?.project.tracks.flatMap((t) => t.clips.flatMap((c) => (c.content.type === "text" ? (c.content.style.fontFamily ?? "") : []))))].sort().join("\n");

export function watchTeams() {
  let fonts = "";
  const offEditor = useEditor.subscribe((s, before) => {
    if (s.view !== before.view) tellLeft();
    if (s.snap === before.snap) return;
    follow();
    if (!videoTeam()) return;
    const now = families();
    if (now !== fonts) void tellFonts();
    fonts = now;
  });
  const offTeams = useTeams.subscribe((s, before) => {
    if (s.view !== before.view) {
      follow();
      tellLeft();
    }
    if (s.styles !== before.styles) showProposals();
    if (s.left !== before.left) tellLeft();
    if (s.items !== before.items) void tellFonts();
  });
  follow();
  return () => {
    offEditor();
    offTeams();
  };
}

