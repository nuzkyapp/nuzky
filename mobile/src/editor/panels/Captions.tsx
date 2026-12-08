import { useRouter } from 'expo-router';
import { useEffect, useState } from 'react';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import { create } from 'zustand';

import { call, latestJob, message, startJob, useEngine } from '../../engine';
import { downloadSpeech, refreshModels, useModels } from '../../models';
import { useOnline, useSettings } from '../../settings';
import { liquidGlass } from '../../theme';
import type { Project } from '../../types';
import { CaptionsPanel } from '../CaptionsPanel';
import { openPanel } from '../state';

/** Captions wait for a model download that started for them, also after their panel closed. */
const useAfterDownload = create<{ preset: string | null }>(() => ({ preset: null }));

function makeCaptions(preset: string, cellular: boolean) {
  const { speechModel, exactTiming } = useSettings.getState();
  return startJob('captions', { model: speechModel, measureWords: exactTiming, preset }).catch(async (e) => {
    if (!String(e).includes('MODEL_MISSING')) throw e;
    await refreshModels();
    useAfterDownload.setState({ preset });
    await downloadSpeech(cellular);
  });
}

/** Makes captions after the model download they waited for, wherever the editor is then. */
export function useCaptionsAfterDownload() {
  const downloadId = useModels((s) => s.download);
  const download = useEngine((s) => (downloadId ? s.jobs[downloadId] : undefined));
  const { cellular } = useOnline();
  useEffect(() => {
    const { preset } = useAfterDownload.getState();
    if (!download?.done || preset === null) return;
    useAfterDownload.setState({ preset: null });
    if (!download.error) makeCaptions(preset, cellular).catch((e) => useEngine.setState({ error: message(e) }));
  }, [download?.done]);
}

export function CaptionsTool({ project }: { project: Project }) {
  const router = useRouter();
  const insets = useSafeAreaInsets();
  const settings = useSettings();
  const speech = useModels((s) => s.speech);
  const { cellular } = useOnline();
  const captionsJob = useEngine(latestJob('captions'));
  const downloadId = useModels((s) => s.download);
  const download = useEngine((s) => (downloadId ? s.jobs[downloadId] : undefined));
  const [preset, setPreset] = useState('Karaoke');
  const words = project.tracks
    .filter((t) => t.kind === 'text')
    .flatMap((t) => t.clips)
    .reduce((n, c) => n + (c.content.type === 'text' ? c.content.text.split(/\s+/).filter(Boolean).length : 0), 0);
  const running = download && !download.done ? download : captionsJob;
  const chooseModel = () => router.push({ pathname: '/captions-model', params: { from: 'Captions' } });

  return (
    <CaptionsPanel
      models={speech}
      model={settings.speechModel}
      exactTimes={settings.exactTiming}
      preset={preset}
      words={words}
      language={captionsJob?.result?.language}
      job={running}
      bottom={liquidGlass ? Math.max(insets.bottom - 8, 12) : insets.bottom}
      onModel={chooseModel}
      onExactTimes={chooseModel}
      onPreset={setPreset}
      onMake={() => makeCaptions(preset, cellular).catch((e) => useEngine.setState({ error: message(e) }))}
      onCancel={() => running && call('cancel', { id: running.id })}
      onClose={() => openPanel(null)}
    />
  );
}
