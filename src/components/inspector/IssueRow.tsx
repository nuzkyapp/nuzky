import { AlertTriangle, Download, Sparkles } from "lucide-react";
import { acceptVersion, fixEffectsWithAi, isMissing, isOlder, issueRow, type EffectIssue } from "../../lib/plugins";
import { stopInstall, useGallery } from "../../lib/gallery";
import { getMissing } from "../../lib/sharedLooks";
import { Button, LockReason, ProgressBar } from "../ui";

const ACTION = "ml-3 h-7 gap-1 px-2 text-[12px] text-accent! hover:text-accent!";

/** Why an effect or a transition is not drawn as the project was made, and what helps. */
export function IssueRow({ issue }: { issue: EffectIssue }) {
  const installing = useGallery((s) => s.installing);
  return (
    <div className="flex flex-col items-start gap-1.5" data-effect-issue={`${issue.plugin}/${issue.effect}`}>
      <p role="status" className="flex items-start gap-1.5 text-[12px] text-muted">
        <AlertTriangle size={14} className="mt-px shrink-0 text-warn" />
        <span>{issueRow(issue)}</span>
      </p>
      {issue.broken && (
        <Button variant="ghost" className={ACTION} onClick={() => fixEffectsWithAi([issue])}>
          <Sparkles size={13} /> Fix with AI
        </Button>
      )}
      {installing?.id === issue.plugin ? (
        <div className="ml-5 flex items-center gap-2 self-stretch">
          <ProgressBar value={installing.percent / 100} label={`Adding ${issue.name}`} className="flex-1" />
          <LockReason.Provider value={null}>
            <Button variant="ghost" className="h-7 px-2 text-[12px]" onClick={() => void stopInstall()}>
              Stop
            </Button>
          </LockReason.Provider>
        </div>
      ) : (isMissing(issue) || isOlder(issue)) && (
        <Button disabled={!!installing} disabledReason={installing ? "Another one is being added" : undefined} variant="ghost" className={ACTION} onClick={() => void getMissing([issue])}>
          <Download size={13} /> Get from gallery
        </Button>
      )}
      {issue.installed && (
        <Button variant="ghost" className={ACTION} onClick={() => void acceptVersion(issue)}>
          Use version {issue.installed}
        </Button>
      )}
    </div>
  );
}
