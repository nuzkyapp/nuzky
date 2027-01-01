import { ArrowUpFromLine, AudioLines, Images, type LucideIcon } from 'lucide-react-native';
import { useState, type ReactNode } from 'react';
import { Text, View } from 'react-native';

import {
  AUDIO_FORMATS,
  FRAME_RATES,
  LOUDNESS,
  NO_SOUND,
  PRESETS,
  RESOLUTIONS,
  downloadNote,
  fitPart,
  fits,
  heard,
  presetOf,
  presetOptions,
  presetSize,
} from '../../../../src/lib/exportOptions';
import { US, clock, posterTime } from '../../../../src/lib/time';
import type { ExportModels, ExportRequest, TimeRange } from '../../../../src/lib/types';
import { showActionSheet } from '../../ActionSheet';
import { useEngine } from '../../engine';
import { fileName } from '../../files';
import { setSettings, useSettings } from '../../settings';
import { LARGE_TEXT, color, gallery, time } from '../../theme';
import { useChapterList } from '../../transcript';
import type { Clip, Project } from '../../types';
import { Group, Row, Segmented } from '../../ui';
import { QUALITIES, useAnswer, type Estimate } from '../exportQuality';
import { mainClips, projectDuration } from '../state';
import { Frame, Page, Picture, Stage, styles } from './Frame';
import { RangePicker } from './RangePicker';
import { choose, exportFile, useExporting } from './exporting';
import { fileSize, freeSpace } from './size';

const NO_CAPTIONS = 'No captions yet. Make them in Captions first.';
const NO_CHAPTERS = 'No chapters yet. Suggest them in Transcript first.';
const WHOLE_ONLY = 'Saved only with the whole video.';
const LOOKING = 'Nuzky is still looking at the clips. Try again in a moment.';

/** The settings that show in place of the rows. */
export type PageId = 'quality' | 'range' | 'beside' | null;
export type PageProps = { project: Project; page: PageId; setPage: (page: PageId) => void };

/** What this project can export. */
type Offers = { hdr: string | null; models: ExportModels; captions: string[] };

/** The part that goes into the file, inside a video that got shorter meanwhile, and how long the file is. */
function usePart(project: Project) {
  const part = useExporting((s) => s.part);
  const duration = projectDuration(project);
  const range = part && fitPart(part, duration);
  return { range, length: range ? range.endUs - range.startUs : duration };
}

const rangeText = (range: TimeRange | null) => (range ? `${clock(range.startUs, 2)} to ${clock(range.endUs, 2)}` : 'Whole video');

/** Chooses the whole video or a part of it. */
function RangePage({
  project,
  range,
  onShow,
  onClose,
}: {
  project: Project;
  range: TimeRange | null;
  onShow: (t: number) => void;
  onClose: () => void;
}) {
  const firstPart = useExporting((s) => s.firstPart);
  const setPart = (part: TimeRange | null) => useExporting.setState(part ? { part, firstPart: part } : { part });
  return (
    <Page title="Range" onClose={onClose}>
      <Row
        label="Export"
        style={rowStyle}
        right={
          <Segmented
            label="Range"
            options={[
              { value: 'whole', label: 'Whole video' },
              { value: 'part', label: 'Part' },
            ]}
            value={range ? 'part' : 'whole'}
            onChange={(to) => {
              setPart(to === 'part' ? firstPart : null);
              if (to === 'part') onShow(firstPart.startUs);
            }}
          />
        }
      />
      {range && <RangePicker project={project} durationUs={projectDuration(project)} part={range} onChange={setPart} onShow={onShow} />}
    </Page>
  );
}

/** Under the settings: about how big the file gets, what it is and what is free on the phone. */
export function SizeLine({ size, facts }: { size: string | null; facts?: string }) {
  const [free] = useState(freeSpace);
  return (
    <>
      <Text maxFontSizeMultiplier={LARGE_TEXT} style={styles.lineMain}>
        {size ?? ' '}
      </Text>
      <Text numberOfLines={1} maxFontSizeMultiplier={LARGE_TEXT} style={styles.lineMore}>
        {facts}
      </Text>
      {free !== null && (
        <Text maxFontSizeMultiplier={LARGE_TEXT} style={styles.lineEnd}>
          {fileSize(free)} free
        </Text>
      )}
    </>
  );
}

export function VideoExport({ project, page, setPage }: PageProps) {
  const options = useExporting((s) => s.options)!;
  const busy = useExporting((s) => s.busy);
  const saveToAlbum = useSettings((s) => s.saveToAlbum);
  const playhead = useEngine((s) => s.transport.tUs);
  const epoch = useEngine((s) => s.snapshot?.sessionEpoch);
  const [shown, setShown] = useState<number | null>(null);
  const { range, length } = usePart(project);
  const chapters = useChapterList();
  const offers = useAnswer<Offers>('exportOffers', busy ? null : { name: fileName(project.name), epoch }).answer;
  const hdr = options.hdr === true && offers?.hdr === null;
  const asked = { ...options, hdr, srt: false, chapters: false };
  const { answer: estimate, asking } = useAnswer<Estimate>('exportEstimate', { options: asked, epoch });

  const asksH264 = options.codec === 'h264' && options.encoder === 'hardware';
  const onlyH264 = !hdr && !asksH264 && !asking && estimate?.codec === 'H.264';
  const h264 = !hdr && (asksH264 || onlyH264);

  const noCaptions = !offers?.captions.length ? NO_CAPTIONS : null;
  const noChapters = !chapters?.chapters.length ? NO_CHAPTERS : (chapters.problem ?? null);
  const srt = !!options.srt && !noCaptions && !range;
  const texts = !!options.chapters && !noChapters && !range;
  const request: ExportRequest = { ...options, hdr, srt, chapters: texts, range };
  const why = !offers && (options.hdr || options.srt) ? LOOKING : (estimate?.refused ?? null);

  const preset = options.preset ? presetOf(options.preset) : null;
  const choosePreset = () => {
    const fitting = PRESETS.filter((p) => fits(p.id, project.canvas));
    const others = PRESETS.filter((p) => !fits(p.id, project.canvas));
    const labels = [
      'Custom',
      ...fitting.map((p) => `${p.label} · ${presetSize(p)}`),
      ...others.map((p) => `${p.label} · needs ${p.ratio.join(':')}`),
    ];
    showActionSheet(
      {
        title: 'Preset',
        options: [...labels, 'Cancel'],
        cancelButtonIndex: labels.length,
        disabledButtonIndices: others.map((_, i) => 1 + fitting.length + i),
        userInterfaceStyle: 'dark',
      },
      (i) => {
        if (i === 0) return choose({ preset: null });
        const picked = fitting[i - 1];
        if (picked && picked.id !== options.preset) choose({ ...presetOptions(picked.id, project.canvas), encoder: options.encoder });
      },
    );
  };

  const resolution = RESOLUTIONS.find((r) => r.id === options.resolution)?.label;
  const quality = QUALITIES.find((q) => q.value === options.quality)?.label;
  const beside = [srt && 'Captions', texts && 'Chapters'].filter(Boolean).join(', ');
  const hdrWhy = offers ? offers.hdr && (options.hdr ? `${offers.hdr} It exports in SDR.` : offers.hdr) : 'Looking at the clips…';

  const pages: Record<Exclude<PageId, null>, ReactNode> = {
    quality: (
      <Page title="Quality" onClose={() => setPage(null)}>
        <Row
          label="Resolution"
          style={rowStyle}
          right={
            <Segmented
              label="Resolution"
              options={RESOLUTIONS.map((r) => ({ value: r.id, label: r.label }))}
              value={options.resolution}
              onChange={(resolution) => choose({ resolution })}
              segmentStyle={segment}
            />
          }
        />
        <Row
          label="Frame rate"
          style={rowStyle}
          right={
            <Segmented
              label="Frame rate"
              options={FRAME_RATES.map((fps) => ({ value: fps, label: String(fps) }))}
              value={options.fps}
              onChange={(fps) => choose({ fps })}
              segmentStyle={segment}
            />
          }
        />
        <Row
          label="Quality"
          style={rowStyle}
          right={
            <Segmented
              label="Quality"
              options={QUALITIES}
              value={options.quality}
              onChange={(quality) => choose({ quality })}
              segmentStyle={segment}
            />
          }
        />
        <Row
          label="Format"
          detail={hdr ? 'HDR is always HEVC.' : onlyH264 ? 'This phone writes only H.264 at this size.' : h264 ? 'Plays on older computers and TVs. A larger file.' : undefined}
          style={rowStyle}
          right={
            <Segmented
              label="Format"
              options={[
                { value: 'hevc', label: 'HEVC' },
                { value: 'h264', label: 'H.264' },
              ]}
              value={h264 ? 'h264' : 'hevc'}
              disabled={hdr || onlyH264}
              onChange={(to) => choose({ codec: 'h264', encoder: to === 'h264' ? 'hardware' : 'auto' })}
              segmentStyle={segment}
            />
          }
        />
        <Row
          label="Dynamic range"
          detail={hdr ? 'HLG, as iPhones record. Flatter on non-HDR screens.' : (hdrWhy ?? undefined)}
          style={rowStyle}
          right={
            <Segmented
              label="Dynamic range"
              options={[
                { value: 'sdr', label: 'SDR' },
                { value: 'hdr', label: 'HDR' },
              ]}
              value={hdr ? 'hdr' : 'sdr'}
              disabled={!!hdrWhy}
              onChange={(to) => choose({ hdr: to === 'hdr' })}
              segmentStyle={segment}
            />
          }
        />
      </Page>
    ),
    range: <RangePage project={project} range={range} onShow={setShown} onClose={() => setPage(null)} />,
    beside: (
      <Page title="Also save" onClose={() => setPage(null)}>
        <Row
          label="Captions as .srt"
          detail={range ? WHOLE_ONLY : !offers ? 'Looking at the captions…' : (noCaptions ?? manyFiles(offers.captions))}
          disabled={!!noCaptions || !!range}
          toggle={{ value: srt, onChange: (srt) => choose({ srt }) }}
        />
        <Row
          label="Chapters as text"
          detail={range ? WHOLE_ONLY : (noChapters ?? undefined)}
          disabled={!!noChapters || !!range}
          toggle={{ value: texts, onChange: (chapters) => choose({ chapters }) }}
        />
      </Page>
    ),
  };

  const inside = ({ startUs, durationUs }: Clip) => !range || (startUs < range.endUs && startUs + durationUs > range.startUs);
  const clips = mainClips(project).filter(inside).length;
  const at = range ? (shown ?? range.startUs) : playhead || posterTime(length);
  const size = estimate && `About ${fileSize((estimate.bytesPerSecond[options.quality] * length) / US)}`;
  return (
    <Frame
      stage={
        <Stage project={project} facts={`${formatOf(project)} · ${time(length)} · ${clips} ${clips === 1 ? 'clip' : 'clips'}`}>
          {(box) => <Picture project={project} box={box} tUs={at} durationUs={length} />}
        </Stage>
      }
      settings={
        page && !busy ? (
          pages[page]
        ) : (
          <Group>
            <Row
              label="Preset"
              value={preset?.label ?? 'Custom'}
              detail={preset ? 'Sound levelled up to −14 LUFS' : undefined}
              disabled={busy}
              onPress={choosePreset}
            />
            <Row
              label="Quality"
              value={[resolution, `${options.fps} fps`, quality, hdr && 'HDR'].filter(Boolean).join(' · ')}
              disabled={busy}
              onPress={() => setPage('quality')}
            />
            <Row label="Range" value={rangeText(range)} disabled={busy} onPress={() => setPage('range')} />
            <Row label="Also save" value={beside || 'Nothing'} disabled={busy} onPress={() => setPage('beside')} />
          </Group>
        )
      }
      line={<SizeLine size={size} facts={estimate ? `${estimate.codec} · AAC` : undefined} />}
      note={offers && offers.models.sizeMb > 0 ? downloadNote(offers.models) : null}
      action={{
        label: saveToAlbum ? `Export to ${gallery}` : 'Export',
        Icon: saveToAlbum ? Images : ArrowUpFromLine,
        why,
        onPress: () => exportFile(request, null),
      }}
    />
  );
}

/** Only one file per language needs its name said. */
const manyFiles = (names: string[]) => (names.length > 1 ? names.join(' · ') : undefined);

/** The sound alone, to edit elsewhere or to publish as a podcast. */
export function SoundExport({ project, page, setPage }: PageProps) {
  const options = useExporting((s) => s.options)!;
  const busy = useExporting((s) => s.busy);
  const sound = useSettings((s) => s.exportSound);
  const { range, length } = usePart(project);
  const format = AUDIO_FORMATS.find((f) => f.id === sound.format) ?? AUDIO_FORMATS[0];
  const loudness = LOUDNESS.find((l) => l.id === sound.loudness) ?? LOUDNESS[0];
  const loud = ({ id, label }: (typeof LOUDNESS)[number]) => (id === 'project' ? label : `${label} LUFS`);
  const chooseLoudness = () =>
    showActionSheet(
      { title: 'Loudness', options: [...LOUDNESS.map(loud), 'Cancel'], cancelButtonIndex: LOUDNESS.length, userInterfaceStyle: 'dark' },
      (i) => LOUDNESS[i] && setSettings({ exportSound: { ...sound, loudness: LOUDNESS[i].id } }),
    );
  const request: ExportRequest = {
    ...options,
    preset: null,
    srt: false,
    chapters: false,
    hdr: false,
    audioOnly: true,
    audioLoudness: loudness.id,
    range,
  };
  return (
    <Frame
      stage={
        <Stage project={project} facts={time(length)}>
          {(box) => <IconCard size={Math.min(box.height, 160)} Icon={AudioLines} />}
        </Stage>
      }
      settings={
        page === 'range' && !busy ? (
          <RangePage project={project} range={range} onShow={() => {}} onClose={() => setPage(null)} />
        ) : (
          <Group>
            <Row
              label="Format"
              style={rowStyle}
              right={
                <Segmented
                  label="Format"
                  options={AUDIO_FORMATS.map((f) => ({ value: f.id, label: f.label }))}
                  value={format.id}
                  disabled={busy}
                  onChange={(id) => setSettings({ exportSound: { ...sound, format: id } })}
                  segmentStyle={segment}
                />
              }
            />
            <Row label="Loudness" value={loud(loudness)} disabled={busy} onPress={chooseLoudness} />
            <Row label="Range" value={rangeText(range)} disabled={busy} onPress={() => setPage('range')} />
          </Group>
        )
      }
      line={
        <SizeLine
          size={`${format.exact ? '' : 'About '}${fileSize((format.bytesPerSecond * length) / US)}`}
          facts={format.facts.slice(format.label.length + 3)}
        />
      }
      action={{
        label: 'Export',
        Icon: ArrowUpFromLine,
        why: heard(project) ? null : NO_SOUND,
        onPress: () => exportFile(request, format.id),
      }}
    />
  );
}

export function IconCard({ size, Icon }: { size: number; Icon: LucideIcon }) {
  return (
    <View style={[styles.card, iconCard, { width: size, height: size }]}>
      <Icon size={size * 0.36} color={color.fg} strokeWidth={1.5} />
      <View pointerEvents="none" style={styles.cardRim} />
    </View>
  );
}

const iconCard = { alignItems: 'center', justifyContent: 'center' } as const;
const rowStyle = { paddingRight: 8 };
/** Four resolutions and five frame rates beside their label on a narrow phone. */
const segment = { minHeight: 38, paddingHorizontal: 8 };

/** The shape of the video, as 9:16. */
export function formatOf({ canvas: { width, height } }: Project): string {
  const d = (a: number, b: number): number => (b ? d(b, a % b) : a);
  return `${width / d(width, height)}:${height / d(width, height)}`;
}
