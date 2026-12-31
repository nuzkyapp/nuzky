import { agentName, useAgent } from "./agent";
import { currentEpoch, lockWhy, readOnlyWhy, showError, toast, useEditor, whenIdle } from "./store";
import { moveVideo, teamOf, useTeams } from "./teams";

/** The team the open video is for while the account is in it, else null. */
export const videoTeam = () => teamOf(useTeams.getState().view, useEditor.getState().snap?.project.team?.id);

/** Text that ends a sentence with a team's or a thing's name, which may end in a full stop itself, as "Alpine Co." does. */
export const sentence = (text: string) => (/[.!?…]$/.test(text) ? text : `${text}.`);

/** Why the open video cannot change whose it is now, or null. */
export function moveBlocked(): string | null {
  const editor = useEditor.getState();
  const { status, agent } = useAgent.getState();
  if (editor.snap?.readOnly) return readOnlyWhy(editor.snap);
  if (editor.aiRun) return `${status === "idle" ? "AI" : agentName(agent).replace(/ Code$/, "")} is editing this video. You can switch when it's done.`;
  return lockWhy(editor);
}

export function useMoveBlocked(): string | null {
  useEditor(moveBlocked);
  return useAgent(moveBlocked);
}

/** Makes the open video one of a team, or with null a personal one, and offers the way back. Nothing in the video changes. */
export async function switchVideo(team: string | null) {
  const name = teamOf(useTeams.getState().view, team)?.team.name;
  try {
    // The edits made just before are the video's too.
    await whenIdle();
    const before = await moveVideo(team);
    if (before === undefined) return;
    const epoch = currentEpoch();
    const still = () => currentEpoch() === epoch && !useEditor.getState().aiRun && (useEditor.getState().snap?.project.team?.id ?? null) === team;
    const back = before === null || teamOf(useTeams.getState().view, before);
    toast({
      kind: "info",
      text: name ? sentence(`Now for ${name}`) : "Now a personal video.",
      detail: "What's in the video stays as it is.",
      action: back ? { label: "Undo", valid: still, run: () => void moveVideo(before).catch(showError) } : undefined,
    });
  } catch (e) {
    showError(e);
  }
}
