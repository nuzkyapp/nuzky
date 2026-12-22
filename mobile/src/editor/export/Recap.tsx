import { ArrowUpFromLine, Images } from 'lucide-react-native';
import { useEffect, useState } from 'react';

import { when } from '../../../../src/lib/time';
import { downloadNote } from '../../../../src/lib/exportOptions';
import type { ExportModels, ProjectVersion, RecapInfo } from '../../../../src/lib/types';
import { showActionSheet } from '../../ActionSheet';
import { call, message, useEngine } from '../../engine';
import { fileName } from '../../files';
import { hourCycle } from '../../phone';
import { setSettings, useSettings } from '../../settings';
import { gallery } from '../../theme';
import type { Project } from '../../types';
import { Group, Row } from '../../ui';
import { useAnswer } from '../exportQuality';
import { Note } from '../parts';
import { Frame, Picture, Stage } from './Frame';
import { exportRecap, useExporting } from './exporting';

const EVERYTHING = 'Everything cut since import';
/** How many AI runs Shows offers, the newest first. */
const RUNS = 8;

type Run = { runId: string; label: string; atMs: number };
const runLabel = (run: Run) => `${run.label} · ${when(run.atMs, hourCycle())}`;

/** A short vertical video of how the recording became the cut. */
export function RecapExport({ project }: { project: Project }) {
  const busy = useExporting((s) => s.busy);
  const chosen = useExporting((s) => s.run);
  const endCard = useSettings((s) => s.recapEndCard);
  const saveToAlbum = useSettings((s) => s.saveToAlbum);
  const playhead = useEngine((s) => s.transport.tUs);
  const epoch = useEngine((s) => s.snapshot?.sessionEpoch);
  const [runs, setRuns] = useState<Run[]>([]);
  const { answer, error, asking } = useAnswer<RecapInfo>('recapInfo', { runId: chosen, epoch });
  const info = asking ? null : answer;
  const models = useAnswer<{ models: ExportModels }>('exportOffers', busy ? null : { name: fileName(project.name), epoch }).answer?.models;

  useEffect(() => {
    let live = true;
    call<ProjectVersion[]>('versions', { limit: 200, epoch }).then(
      (versions) => {
        const seen = new Set<string>();
        const found = versions.flatMap(({ runId, label, atMs }) =>
          runId && !seen.has(runId) && seen.add(runId) ? [{ runId, label, atMs }] : [],
        );
        if (live) setRuns(found.slice(0, RUNS));
      },
      (e) => live && useEngine.setState({ error: message(e) }),
    );
    return () => {
      live = false;
    };
  }, [epoch]);

  const run = runs.find((r) => r.runId === chosen);
  const chooseRun = () =>
    showActionSheet(
      {
        title: 'Shows',
        options: [EVERYTHING, ...runs.map(runLabel), 'Cancel'],
        cancelButtonIndex: runs.length + 1,
        userInterfaceStyle: 'dark',
      },
      (i) => i <= runs.length && useExporting.setState({ run: i === 0 ? null : runs[i - 1].runId }),
    );
  const nothing = chosen ? 'Nothing was cut in this run' : 'Nothing was cut since the import';
  const result = error ? 'Unavailable' : !info ? 'Counting…' : info.cuts === 0 ? 'No cuts' : `${info.before} → ${info.after}`;
  const why =
    error ?? (!info ? 'Nuzky is still counting what was cut.' : info.cuts === 0 ? `${nothing}, so a recap has nothing to show.` : null);
  const silent = info?.untranscribed ?? [];
  const [has, it] = silent.length === 1 ? ['has', 'it'] : ['have', 'them'];
  return (
    <Frame
      stage={
        <Stage project={project} facts={info && info.cuts > 0 ? `9:16 · ${info.cuts} ${info.cuts === 1 ? 'cut' : 'cuts'}` : '9:16'}>
          {(box) => <Picture project={project} box={box} tUs={playhead} />}
        </Stage>
      }
      settings={
        <>
          <Group>
            <Row label="Shows" value={run ? runLabel(run) : chosen ? 'An AI run' : EVERYTHING} disabled={busy} onPress={chooseRun} />
            <Row label="Result" value={result} detail={(info?.cuts === 0 ? nothing : info?.removed) ?? undefined} />
            <Row
              label="End card"
              detail="Cut in Nuzky · nuzky.app"
              disabled={busy}
              toggle={{ value: endCard, onChange: (recapEndCard) => setSettings({ recapEndCard }) }}
            />
          </Group>
          {silent.length > 0 && (
            <Note
              text={`${silent.join(', ')} ${has} no transcript, so the recap shows no words. Transcribe ${it} in Transcript first to include them.`}
            />
          )}
        </>
      }
      note={models && models.sizeMb > 0 ? downloadNote(models) : null}
      action={{
        label: saveToAlbum ? `Export to ${gallery}` : 'Export',
        Icon: saveToAlbum ? Images : ArrowUpFromLine,
        why,
        onPress: exportRecap,
      }}
    />
  );
}
