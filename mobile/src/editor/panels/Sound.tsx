import { router } from 'expo-router';
import { Activity, ChartNoAxesColumn, Gauge, Mic, Replace, Unlink } from 'lucide-react-native';

import { call, edit, message, useEngine } from '../../engine';
import type { Clip, Project } from '../../types';
import { isMusic, useBeats } from '../beats';
import { SliderRow } from '../parts';
import { useLock } from '../state';
import type { Item, ItemTool } from '../tools';
import { ToolPanel } from '../ToolPanel';
import { BeatsPanel } from './Beats';
import { SpeedPanel } from './Speed';
import { VoicePanel } from './Voice';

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

const voiceOn = (clip: Clip) => {
  const c = media(clip);
  return !!c && (c.cleanVoice || (c.dereverb ?? 0) > 0 || (c.leveler ?? 0) > 0 || !!c.normalize);
};

export const SOUND_ACTIONS: ItemTool[] = [
  { id: 'soundSpeed', label: 'Speed', Icon: Gauge, kinds: ['audio'], Panel: SpeedPanel },
  {
    id: 'soundReplace',
    label: 'Replace',
    Icon: Replace,
    kinds: ['audio'],
    when: ({ clip }) => !!media(clip),
    run: async () => router.push({ pathname: '/sounds', params: { as: 'replace' } }),
  },
  {
    id: 'beats',
    label: 'Beats',
    Icon: Activity,
    kinds: ['audio'],
    when: ({ track, clip }, project) => isMusic(project, track, clip),
    useOn: ({ clip }) => useBeats((s) => !!s.plans[clip.id]?.current),
    Panel: BeatsPanel,
  },
  {
    id: 'voice',
    label: 'Voice',
    Icon: Mic,
    kinds: ['audio', 'video', 'overlay'],
    when: hasSound,
    useOn: ({ clip }) => voiceOn(clip),
    Panel: VoicePanel,
  },
  {
    id: 'detach',
    label: 'Detach',
    Icon: Unlink,
    kinds: ['video', 'overlay'],
    when: ({ clip }, project) => canDetach(project, clip),
    run: ({ clip }) => edit([{ type: 'detachAudio', clipId: clip.id }]).then(() => {}),
  },
];

/** Stops a sound preview, as when its list closes. */
export const stopSound = () => call('stopSound').catch(() => {});
