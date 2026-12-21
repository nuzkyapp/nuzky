import { Activity, ChartNoAxesColumn, Mic, Unlink } from 'lucide-react-native';
import { create } from 'zustand';

import { call, edit, message, runJob, useEngine } from '../../engine';
import type { Clip, Project } from '../../types';
import { SliderRow } from '../parts';
import { useLock } from '../state';
import type { Item, ItemTool } from '../tools';
import { ToolPanel } from '../ToolPanel';

const FADE_STEP_US = 100_000;
const maxFadeUs = (durationUs: number) => Math.min(10e6, Math.floor(durationUs / 2 / FADE_STEP_US) * FADE_STEP_US);

const media = (clip: Clip) => (clip.content.type === 'media' ? clip.content : null);
const assetOf = (project: Project, clip: Clip) => {
  const content = media(clip);
  return content ? project.assets.find((a) => a.id === content.assetId) : undefined;
};

export const hasSound = ({ clip }: Item, project: Project) => !!assetOf(project, clip)?.hasAudio;

export function FadePanel({ item }: { project: Project; item: Item }) {
  const lock = useLock();
  const content = media(item.clip);
  if (!content) return null;
  const longest = maxFadeUs(item.clip.durationUs);
  const row = (label: string, field: 'fadeInUs' | 'fadeOutUs') => (
    <SliderRow
      label={label}
      value={content[field] / 1e6}
      min={0}
      max={Math.max(FADE_STEP_US, longest) / 1e6}
      step={FADE_STEP_US / 1e6}
      disabled={!!lock || longest === 0}
      format={(v) => `${v.toFixed(1)} s`}
      onDone={(v, key) =>
        edit([{ type: 'updateClip', clipId: item.clip.id, [field]: Math.round(v * 1e6) }], key).catch((e) =>
          useEngine.setState({ error: message(e) }),
        )
      }
    />
  );
  return (
    <ToolPanel title="Fade">
      {row('Fade in', 'fadeInUs')}
      {row('Fade out', 'fadeOutUs')}
    </ToolPanel>
  );
}

type SongBeats = { barsUs: number[] };

/** The bars of each song whose beat was found, by its file, and the songs whose beat shows on their clips. */
export const useBeats = create<{ songs: Record<string, SongBeats>; shown: Record<string, boolean>; finding: string | null }>(() => ({
  songs: {},
  shown: {},
  finding: null,
}));

/** Where the bars of a sound clip's song fall on the timeline, as offsets from the clip's start. */
export function barOffsets(project: Project, clip: Clip): number[] {
  const content = media(clip);
  const asset = assetOf(project, clip);
  const { songs, shown } = useBeats.getState();
  if (!content || !asset || !shown[asset.path]) return [];
  const speed = content.speed || 1;
  return (songs[asset.path]?.barsUs ?? [])
    .map((us) => (us - content.sourceInUs) / speed)
    .filter((offset) => offset >= 0 && offset <= clip.durationUs);
}

async function toggleBeats({ clip }: Item, project: Project) {
  const asset = assetOf(project, clip);
  if (!asset) return;
  const { songs, shown } = useBeats.getState();
  if (shown[asset.path]) return useBeats.setState({ shown: { ...shown, [asset.path]: false } });
  if (!songs[asset.path]) {
    useBeats.setState({ finding: asset.path });
    const job = await runJob('beats', { clipId: clip.id }).finally(() => useBeats.setState({ finding: null }));
    if (job.error) throw new Error(job.error);
    useBeats.setState((s) => ({ songs: { ...s.songs, [asset.path]: { barsUs: job.result.barsUs } } }));
  }
  useBeats.setState((s) => ({ shown: { ...s.shown, [asset.path]: true } }));
}

/** Whether a video clip has its own sound to move to a sound track, as on the desktop. */
function canDetach(project: Project, clip: Clip) {
  const content = media(clip);
  const asset = assetOf(project, clip);
  return !!content && asset?.kind === 'video' && asset.hasAudio && content.speed > 0 && content.volume > 0;
}

export const SOUND_TOOLS: ItemTool[] = [{ id: 'soundFade', label: 'Fade', Icon: ChartNoAxesColumn, kinds: ['audio'], Panel: FadePanel }];

/** Sound fades of a video's own sound, after its volume in the toolbar. */
export const FADE_TOOL: ItemTool = {
  id: 'fade',
  label: 'Fade',
  Icon: ChartNoAxesColumn,
  kinds: ['video', 'overlay'],
  when: hasSound,
  Panel: FadePanel,
};

export const SOUND_ACTIONS: ItemTool[] = [
  {
    id: 'beats',
    label: 'Beats',
    Icon: Activity,
    kinds: ['audio'],
    useOn: ({ clip }, project) => {
      const path = assetOf(project, clip)?.path;
      return useBeats((s) => !!path && (!!s.shown[path] || s.finding === path));
    },
    run: toggleBeats,
  },
  {
    id: 'cleanVoice',
    label: 'Clean voice',
    Icon: Mic,
    kinds: ['audio', 'video', 'overlay'],
    when: hasSound,
    useOn: ({ clip }) => !!media(clip)?.cleanVoice,
    run: ({ clip }) => edit([{ type: 'updateClip', clipId: clip.id, cleanVoice: !media(clip)?.cleanVoice }]).then(() => {}),
  },
  {
    id: 'detach',
    label: 'Detach',
    Icon: Unlink,
    kinds: ['video'],
    when: ({ clip }, project) => canDetach(project, clip),
    run: ({ clip }) => edit([{ type: 'detachAudio', clipId: clip.id }]).then(() => {}),
  },
];

/** Stops a sound preview, as when its list closes. */
export const stopSound = () => call('stopSound').catch(() => {});
