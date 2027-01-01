import { useEffect, useRef } from "react";
import { Loader2 } from "lucide-react";
import { answerShare, nameOf, useTeamShare, type ToShare } from "../../lib/teamShare";
import { teamOf, useTeams } from "../../lib/teams";
import { Button, LockReason, trapTab } from "../ui";

const RIGHTS: Partial<Record<ToShare["kind"], string>> = {
  sound: "Only share music and sounds you have the rights to.",
  "youtube-song": "Only the link is shared, and everyone's Nuzky downloads the song on their computer. Only share music you have the rights to.",
  font: "Only share a font whose licence covers everyone in the team.",
  template: "Only share music and fonts you have the rights to.",
};

/** Asked before music, sounds and fonts go to a team, and before something takes the place of what the team has. */
export function AddToTeamDialog() {
  const asked = useTeamShare((s) => s.asked);
  const busy = useTeamShare((s) => s.busy);
  const team = useTeams((s) => teamOf(s.view, asked?.what.team)?.team.name);
  const dialog = useRef<HTMLDialogElement>(null);
  const open = !!asked && !!team;
  useEffect(() => {
    const d = dialog.current;
    if (!d) return;
    if (!open) return void (d.open && d.close());
    if (!d.open) {
      d.showModal();
      d.focus();
    }
  }, [open]);
  const what = asked?.what;
  const replace = asked?.question === "replace";
  return (
    <dialog
      data-exit
      ref={dialog}
      tabIndex={-1}
      aria-labelledby="team-share-title"
      aria-describedby="team-share-text"
      onCancel={(e) => {
        e.preventDefault();
        void answerShare(false);
      }}
      onKeyDown={(e) => {
        e.stopPropagation();
        if (e.key === "Enter" && e.target === e.currentTarget) void answerShare(true);
        trapTab(e);
      }}
      className="dialog-in overlay overlay-solid fixed inset-0 m-auto w-[440px] max-w-[calc(100vw-48px)] rounded-[20px] p-6 text-fg outline-none backdrop:bg-black/45"
    >
      {/* It edits no project, so an agent's run does not lock it. */}
      <LockReason.Provider value={null}>
        {what && (
          <>
            <h2 id="team-share-title" className="text-[17px] font-semibold leading-[22px] tracking-[-0.025em] [overflow-wrap:anywhere]">
              {replace ? `${team} already has ${what.names.length === 1 ? what.names[0] : "some of these"}` : `Share ${nameOf(what)} with ${team}?`}
            </h2>
            <p id="team-share-text" className="mt-2 text-[13px] leading-[19px] text-fg/85">
              {replace
                ? `Yours takes its place for everyone. The team's version stays in its earlier versions, and videos that use it keep it.`
                : `Everyone in the team can use ${what.names.length === 1 ? "it, and it stays" : "them, and they stay"} there if you leave. ${RIGHTS[what.kind] ?? ""}`}
            </p>
          </>
        )}
        <div className="mt-6 flex justify-end gap-2">
          <Button pill onClick={() => void answerShare(false)}>
            Cancel
          </Button>
          <Button pill variant="primary" disabled={busy} disabledReason="It is being added" onClick={() => void answerShare(true)}>
            {busy && <Loader2 size={14} className="animate-spin" />}
            {busy ? "Adding…" : replace ? "Replace" : "We have the rights"}
          </Button>
        </div>
      </LockReason.Provider>
    </dialog>
  );
}
