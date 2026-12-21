import { useRouter } from 'expo-router';
import { HardDrive, VideoOff } from 'lucide-react-native';

import { Notice } from '../../components/Notice';
import type { Project } from '../../types';
import { ExportDone } from '../ExportDone';
import { ExportSheet } from '../ExportSheet';
import { leaveDone, tryAgain, useExporting } from './exporting';

/** What exporting shows over the editor: its settings, the finished file, and why one did not finish. */
export function Exports({ project }: { project: Project }) {
  const router = useRouter();
  const open = useExporting((s) => s.open);
  const done = useExporting((s) => s.done);
  const cover = useExporting((s) => s.cover);
  const stopped = useExporting((s) => s.stopped);
  return (
    <>
      {open && <ExportSheet project={project} />}
      {done && (
        <ExportDone
          key={done.path}
          result={done}
          title={project.name}
          cover={cover}
          onBack={(files) => leaveDone(files, true)}
          onKeepEditing={(files) => leaveDone(files, false)}
        />
      )}
      {stopped && (
        <Notice
          Icon={stopped.why === 'space' ? HardDrive : VideoOff}
          title={stopped.title}
          text={stopped.text}
          action="Try again"
          onAction={tryAgain}
          more={stopped.why === 'failed' ? { label: 'Report the problem', onPress: () => router.push('/report') } : undefined}
          onClose={() => useExporting.setState({ stopped: null })}
        />
      )}
    </>
  );
}
