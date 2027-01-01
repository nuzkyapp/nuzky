import { useStyle } from "../lib/style";
import { useEditor } from "../lib/store";
import { BugReportDialog } from "./BugReportDialog";
import { DubDialog } from "./DubDialog";
import { OnlineSpeechDialog } from "./OnlineSpeechDialog";
import { EnhanceDialog } from "./EnhanceDialog";
import { ExportDialog } from "./ExportDialog";
import { HistoryDialog } from "./HistoryDialog";
import { Launcher } from "./home/Launcher";
import { NewerProjectDialog } from "./home/NewerProjectDialog";
import { NetworkMediaDialog } from "./home/NetworkMediaDialog";
import { OpenedDraftDialog } from "./home/OpenedDraftDialog";
import { ImproveDialog } from "./ImproveDialog";
import { GoBackDialog } from "./GoBackDialog";
import { KeysQuestionDialog } from "./KeysQuestionDialog";
import { SwitchDialog } from "./home/SwitchConfirm";
import { EnhanceModelDialog, ModelQuestionDialog, SplitSoundDialog, VoiceDialog } from "./ModelQuestionDialog";
import { SettingsDialog } from "./settings/SettingsDialog";
import { SetupDialog } from "./setup/SetupDialog";
import { ShareDialog } from "./ShareDialog";
import { LearnDialog } from "./style/LearnDialog";
import { AddToTeamDialog } from "./team/AddToTeamDialog";
import { SongDialog } from "./team/SongDialog";
import { TeamDialogs } from "./team/TeamDialogs";
import { TemplateDialog } from "./TemplateDialog";
import { useTemplate } from "../lib/template";
import { SaveTemplateDialog } from "./templates/SaveTemplateDialog";
import { WhatsNewDialog } from "./WhatsNewDialog";
import { YoutubeDialog } from "./YoutubeDialog";

export default function Dialogs() {
  const launcher = useEditor((s) => s.launcherOpen);
  // Learning from videos opens from Your style, the top bar or a toast, anywhere.
  const learnOpen = useStyle((s) => s.learnOpen);
  const templateOpen = useTemplate((s) => s.open);
  return (
    <>
      {launcher && <Launcher />}
      <ExportDialog />
      <YoutubeDialog />
      <SetupDialog />
      {learnOpen && <LearnDialog />}
      {templateOpen && <TemplateDialog />}
      <SaveTemplateDialog />
      <SwitchDialog />
      <NewerProjectDialog />
      <NetworkMediaDialog />
      <ModelQuestionDialog kind="speech" />
      <ModelQuestionDialog kind="vision" />
      <ModelQuestionDialog kind="scene" />
      <ModelQuestionDialog kind="separation" />
      <ModelQuestionDialog kind="enhance" />
      <ModelQuestionDialog kind="object" />
      <ModelQuestionDialog kind="voice" />
      <SplitSoundDialog />
      <EnhanceModelDialog />
      <VoiceDialog />
      <DubDialog />
      <EnhanceDialog />
      <OpenedDraftDialog />
      <BugReportDialog />
      <ShareDialog />
      <GoBackDialog />
      <KeysQuestionDialog />
      <ImproveDialog />
      <SettingsDialog />
      <OnlineSpeechDialog />
      <HistoryDialog />
      <WhatsNewDialog />
      <TeamDialogs />
      <AddToTeamDialog />
      <SongDialog />
    </>
  );
}
