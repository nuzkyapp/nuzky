import { Image } from 'expo-image';
import { useRouter } from 'expo-router';
import { ChevronLeft, PaintBucket, Plus, Sparkles, Type, UserRound, WandSparkles, type LucideIcon } from 'lucide-react-native';
import { useEffect, useEffectEvent, useRef, useState } from 'react';
import { Pressable, ScrollView, StyleSheet, Text, TextInput, View, type GestureResponderEvent } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { makeCover } from '../src/ai';
import { KeyboardRoom, LockNote, PanelTabs, SliderRow } from '../src/editor/parts';
import { projectDuration } from '../src/editor/state';
import { useLock, usePresets, type CoverPreset } from '../src/editor/styles';
import { call, edit, latestJob, message, runJob, startJob, useEngine } from '../src/engine';
import { allowVision } from '../src/models';
import { useOnline } from '../src/settings';
import { color, font, time, timecode } from '../src/theme';
import type { Job, Project } from '../src/types';
import { Button, GlassButton, Toggle } from '../src/ui';
import type { Thumbnail, ThumbnailFormat, ThumbnailText, Transform } from '../../src/lib/types';

const FORMATS: { id: ThumbnailFormat; label: string; width: number; height: number }[] = [
  { id: 'cover_9x16', label: '9:16 cover', width: 1080, height: 1920 },
  { id: 'youtube_16x9', label: 'YouTube', width: 1280, height: 720 },
];

const FLAT: Transform = { x: 0, y: 0, scale: 1, rotation: 0, opacity: 1 };
/** A vertical video on a YouTube thumbnail, as the desktop places it: larger, the person on the left third. */
const WIDE_FRAME: Transform = { ...FLAT, scale: 1.4, x: -1 / 6, y: 0.2 };
const WIDE_TEXT = { x: 1 / 6, y: -0.1, maxWidth: 760 };

const BACKGROUNDS = ['#000000', '#ffffff', '#ffd400', '#ff453a', '#2997ff', '#30d158'];

const vertical = (project: Project) => project.canvas.height > project.canvas.width;
const lastFrame = (project: Project) => Math.max(0, projectDuration(project) - Math.ceil(1e6 / project.canvas.fps));

/** The cover in the project, or a new one from the frame at `timeUs`, as the desktop starts one. */
function startCover(project: Project, format: ThumbnailFormat, timeUs: number): Thumbnail {
  const saved = project.thumbnails?.find((t) => t.format === format);
  if (saved) return saved;
  const wide = format === 'youtube_16x9' && vertical(project);
  return {
    format,
    timeUs: Math.round(Math.min(timeUs, lastFrame(project))),
    frame: wide ? WIDE_FRAME : FLAT,
    background: { picture: true, blur: 0, dim: 0, color: '#000000' },
    texts: [],
    outline: null,
  };
}

/** A new text in `preset`'s look, sized and placed for the format as the desktop places it. */
function newText(format: ThumbnailFormat, preset: CoverPreset, wide: boolean): ThumbnailText {
  const k = format === 'youtube_16x9' ? 2 / 3 : 1;
  return {
    text: 'YOUR HOOK',
    style: {
      ...preset.style,
      fontSize: Math.round(preset.style.fontSize * k),
      strokeWidth: preset.style.strokeWidth * k,
      ...(wide ? { maxWidth: WIDE_TEXT.maxWidth } : {}),
    },
    transform: { ...FLAT, ...(wide ? { x: WIDE_TEXT.x, y: WIDE_TEXT.y } : { y: format === 'youtube_16x9' ? -0.2 : 0.12 }) },
    behind: false,
  };
}

const PLACES = [
  { label: 'Top', y: -0.3 },
  { label: 'Middle', y: 0 },
  { label: 'Bottom', y: 0.3 },
];

/** How many frames of the video the strip under the cover shows. */
const STRIP = 7;

type Tool = 'text' | 'background' | null;

type Pick = { timeUs: number; score: number; still: string };

/** The frames AI picks found last, in the project they were found in. */
let picked: { epoch: string; picks: Pick[] } | null = null;

/** What a cover's person is cut out of: its image, or the frame at its time. */
const source = (cover: Thumbnail) => cover.image ?? String(cover.timeUs);

/** The cover without anything that needs its person cut out. */
const withoutPerson = (cover: Thumbnail): Thumbnail => ({
  ...cover,
  texts: cover.texts.map((t) => ({ ...t, behind: false })),
  outline: null,
  background: { ...cover.background, blur: 0, dim: 0 },
});

const running = (job: Job | null) => !!job && !job.done;
const stop = (job: Job | null) => job && call('cancel', { id: job.id }).catch(() => {});

export default function Cover() {
  const router = useRouter();
  const insets = useSafeAreaInsets();
  const project = useEngine((s) => s.snapshot?.project ?? null);
  const playhead = useEngine((s) => s.transport.tUs);
  const thumbsJob = useEngine(latestJob('thumbs'));
  const maskJob = useEngine(latestJob('cover-mask'));
  const pickJob = useEngine(latestJob('cover-pick'));
  const epoch = useEngine((s) => s.snapshot?.sessionEpoch);
  const { cellular } = useOnline();
  const lock = useLock();
  const covers = usePresets()?.covers ?? [];
  const [format, setFormat] = useState<ThumbnailFormat>('cover_9x16');
  const [drafts, setDrafts] = useState<Partial<Record<ThumbnailFormat, Thumbnail>>>({});
  const [selected, setSelected] = useState(0);
  const [tool, setTool] = useState<Tool>(null);
  const [picture, setPicture] = useState<{ uri: string; width: number; height: number } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [strip, setStrip] = useState(0);
  const [stage, setStage] = useState({ width: 0, height: 0 });
  const [masks, setMasks] = useState(0);
  const [picks, setPicks] = useState<Pick[]>(picked && picked.epoch === epoch ? picked.picks : []);
  const cutting = useRef(false);
  const cut = useRef('');

  const { width: canvasWidth, height: canvasHeight } = project?.canvas ?? { width: 0, height: 0 };
  useEffect(() => {
    if (!canvasWidth) return;
    const k = 160 / Math.max(canvasWidth, canvasHeight);
    const size = { width: Math.round(canvasWidth * k) & ~1, height: Math.round(canvasHeight * k) & ~1 };
    startJob('thumbs', { count: 2 * STRIP, ...size }).catch(() => {});
  }, [epoch, canvasWidth, canvasHeight]);

  const draft = project ? (drafts[format] ?? startCover(project, format, playhead)) : null;
  const key = JSON.stringify(draft);

  /** Cuts the person out of the cover's frame, getting the model first, then draws the cover again with them. */
  const cutOut = useEffectEvent(async (cover: Thumbnail) => {
    if (cutting.current) return;
    cutting.current = true;
    const plain = (why?: unknown) => {
      setDrafts((d) => ({ ...d, [cover.format]: withoutPerson(d[cover.format] ?? cover) }));
      if (why) setError(message(why));
    };
    try {
      if (cut.current === source(cover)) return plain('The person could not be cut out of this frame.');
      if (!(await allowVision('mask', cellular))) return plain();
      const job = await runJob('coverMask', { timeUs: cover.timeUs, image: cover.image, epoch });
      if (job.error) return plain(job.cancelled ? undefined : job.error);
      cut.current = source(cover);
      setMasks((n) => n + 1);
    } catch (e) {
      plain(e);
    } finally {
      cutting.current = false;
    }
  });

  useEffect(() => {
    const cover: Thumbnail | null = JSON.parse(key);
    if (!cover) return;
    let live = true;
    const timer = setTimeout(() => {
      call<{ path: string; width: number; height: number; maskMissing: boolean }>('cover', {
        thumbnail: cover,
        width: cover.format === 'cover_9x16' ? 720 : 960,
      }).then(
        (r) => {
          if (!live) return;
          setPicture({ uri: `file://${r.path}`, width: r.width, height: r.height });
          setError(null);
          if (r.maskMissing) cutOut(cover);
        },
        (e) => live && setError(message(e)),
      );
    }, 80);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [key, masks]);

  if (!project || !draft) return <View style={styles.screen} />;

  const wide = format === 'youtube_16x9' && vertical(project);
  const change = (next: Partial<Thumbnail>) => setDrafts((d) => ({ ...d, [format]: { ...draft, ...next } }));
  const text = draft.texts[selected] ?? null;
  const changeText = (next: Partial<ThumbnailText>) =>
    change({ texts: draft.texts.map((t, i) => (i === selected ? { ...t, ...next } : t)) });
  const addText = () => {
    const outlined = covers.find((p) => p.name === 'Outlined') ?? covers[0];
    if (!outlined) return;
    change({ texts: [...draft.texts, newText(format, outlined, wide)] });
    setSelected(draft.texts.length);
    setTool('text');
  };
  const save = () =>
    edit([{ type: 'setThumbnail', thumbnail: draft }])
      .then(() => router.back())
      .catch((e) => setError(message(e)));

  /** Finds the frames that suit a cover best and takes the best one, unless another frame was chosen meanwhile. */
  const pick = async () => {
    const from = draft.timeUs;
    try {
      if (!(await allowVision('frames', cellular))) return;
      const job = await runJob('coverPick', { format, epoch });
      if (job.error) return job.cancelled || setError(message(job.error));
      const found: Pick[] = job.result.candidates;
      const good = found.filter((c) => c.score >= (found[0]?.score ?? 0) * 0.4);
      if (epoch) picked = { epoch, picks: good };
      setPicks(good);
      if (good[0])
        setDrafts((d) =>
          (d[format] ?? draft).timeUs === from ? { ...d, [format]: { ...(d[format] ?? draft), timeUs: good[0].timeUs } } : d,
        );
    } catch (e) {
      setError(message(e));
    }
  };
  const fit = picture ? Math.min((stage.width - 24) / picture.width, (stage.height - 24) / picture.height) : 0;

  const duration = Math.max(1, lastFrame(project));
  const thumbs: string[] = thumbsJob?.done && thumbsJob.result ? thumbsJob.result : [];
  const shown = Array.from(
    { length: STRIP },
    (_, i) => thumbs[Math.min(thumbs.length - 1, Math.floor(((i + 0.5) / STRIP) * thumbs.length))],
  );
  const pickAt = (e: GestureResponderEvent) => {
    const at = Math.max(0, Math.min(1, e.nativeEvent.locationX / Math.max(1, strip)));
    change({ timeUs: Math.round(at * duration) });
  };
  const share = Math.min(1, draft.timeUs / duration);
  const pickWidth = strip / 7;

  return (
    <View style={styles.screen}>
      <View style={[styles.top, { paddingTop: insets.top }]}>
        <GlassButton Icon={ChevronLeft} label="Back to the editor" onPress={() => router.back()} />
        <PanelTabs
          tabs={FORMATS.map((f) => ({ id: f.id, label: f.label }))}
          value={format}
          onChange={(f) => {
            setFormat(f);
            setSelected(0);
          }}
          label="Cover format"
          style={{ flex: 1 }}
        />
        <Button label="Save" height={44} reason={lock} onPress={save} style={styles.save} />
      </View>
      <View style={styles.stage} onLayout={(e) => setStage(e.nativeEvent.layout)}>
        {picture && fit > 0 && (
          <View style={{ width: picture.width * fit, height: picture.height * fit }}>
            <Image source={{ uri: picture.uri }} contentFit="fill" style={StyleSheet.absoluteFill} />
            <View style={styles.person}>
              {running(maskJob) && (
                <View style={styles.pill}>
                  <Text style={styles.pillLabel}>{maskJob?.phase ?? 'Finding the person'}</Text>
                  <Pressable
                    accessibilityRole="button"
                    accessibilityLabel="Stop finding the person"
                    hitSlop={8}
                    onPress={() => stop(maskJob)}>
                    <Text style={styles.pillStop}>Stop</Text>
                  </Pressable>
                </View>
              )}
              {text && (
                <Pressable
                  accessibilityRole="switch"
                  accessibilityLabel="Text behind person"
                  accessibilityState={{ checked: text.behind }}
                  onPress={() => changeText({ behind: !text.behind })}
                  style={styles.pill}>
                  <UserRound size={12} color={color.fg} />
                  <Text style={styles.pillLabel}>Text behind person</Text>
                  <View style={[styles.mini, text.behind && styles.miniOn]}>
                    <View style={styles.miniKnob} />
                  </View>
                </Pressable>
              )}
            </View>
          </View>
        )}
        {error && <Text style={styles.error}>{error}</Text>}
      </View>
      <View style={[styles.panel, { paddingBottom: tool ? 12 : 8 }]}>
        <LockNote reason={lock} />
        {tool === 'text' ? (
          <View style={styles.section} pointerEvents={lock ? 'none' : 'auto'}>
            <ScrollView
              horizontal
              keyboardShouldPersistTaps="handled"
              showsHorizontalScrollIndicator={false}
              contentContainerStyle={styles.chips}>
              {draft.texts.map((t, i) => (
                <Pressable
                  key={i}
                  accessibilityRole="button"
                  accessibilityState={{ selected: i === selected }}
                  onPress={() => setSelected(i)}
                  style={[styles.chip, i === selected && styles.chipOn]}>
                  <Text numberOfLines={1} style={[styles.chipLabel, i === selected && { color: color.accent }]}>
                    {t.text || 'Text'}
                  </Text>
                </Pressable>
              ))}
              <Pressable accessibilityRole="button" accessibilityLabel="Add text" onPress={addText} style={styles.chip}>
                <Plus size={14} color={color.fg} />
              </Pressable>
            </ScrollView>
            {text && (
              <>
                <TextInput
                  accessibilityLabel="Cover text"
                  value={text.text}
                  onChangeText={(t) => changeText({ text: t })}
                  keyboardAppearance="dark"
                  selectionColor={color.accent}
                  style={styles.field}
                />
                <ScrollView
                  horizontal
                  keyboardShouldPersistTaps="handled"
                  showsHorizontalScrollIndicator={false}
                  contentContainerStyle={styles.chips}>
                  {covers.map((p) => (
                    <Pressable
                      key={p.name}
                      accessibilityRole="button"
                      onPress={() => changeText({ style: newText(format, p, wide).style })}
                      style={[styles.chip, text.style.fontSize === newText(format, p, wide).style.fontSize && styles.chipOn]}>
                      <Text style={styles.chipLabel}>{p.name}</Text>
                    </Pressable>
                  ))}
                  {PLACES.map((place) => (
                    <Pressable
                      key={place.label}
                      accessibilityRole="button"
                      onPress={() => changeText({ transform: { ...text.transform, x: wide ? WIDE_TEXT.x : 0, y: place.y } })}
                      style={[styles.chip, Math.abs(text.transform.y - place.y) < 0.01 && styles.chipOn]}>
                      <Text style={styles.chipLabel}>{place.label}</Text>
                    </Pressable>
                  ))}
                  <Pressable
                    accessibilityRole="button"
                    onPress={() => {
                      change({ texts: draft.texts.filter((_, i) => i !== selected) });
                      setSelected(0);
                    }}
                    style={styles.chip}>
                    <Text style={[styles.chipLabel, { color: color.danger }]}>Remove</Text>
                  </Pressable>
                </ScrollView>
              </>
            )}
            <KeyboardRoom />
          </View>
        ) : tool === 'background' ? (
          <View style={styles.section}>
            <Text style={styles.heading}>Background</Text>
            <View style={styles.swatches}>
              {BACKGROUNDS.map((c) => (
                <Pressable
                  key={c}
                  accessibilityRole="button"
                  accessibilityLabel={`Background ${c}`}
                  accessibilityState={{ selected: draft.background.color === c }}
                  onPress={() => change({ background: { ...draft.background, color: c } })}
                  style={[styles.swatch, draft.background.color === c && styles.swatchOn]}>
                  <View style={[styles.swatchFill, { backgroundColor: c }]} />
                </Pressable>
              ))}
            </View>
            <SliderRow
              label="Blur"
              value={Math.round(draft.background.blur * 100)}
              min={0}
              max={100}
              onDone={(v) => change({ background: { ...draft.background, blur: v / 100 } })}
            />
            <SliderRow
              label="Dim"
              value={Math.round(draft.background.dim * 100)}
              min={0}
              max={100}
              onDone={(v) => change({ background: { ...draft.background, dim: v / 100 } })}
            />
            <View style={styles.frameHead}>
              <Text style={styles.option}>Line around person</Text>
              <Toggle
                label="Line around person"
                value={!!draft.outline}
                onChange={(on) => change({ outline: on ? { color: '#ffffff', width: format === 'youtube_16x9' ? 10 : 14 } : null })}
              />
            </View>
          </View>
        ) : (
          <View style={styles.section}>
            <View style={styles.frameHead}>
              <Text style={styles.heading}>Frame</Text>
              <Text style={styles.frameTime}>{timecode(draft.timeUs)}</Text>
            </View>
            <View
              style={styles.strip}
              onLayout={(e) => setStrip(e.nativeEvent.layout.width)}
              onStartShouldSetResponder={() => !lock}
              onResponderGrant={pickAt}
              onResponderMove={pickAt}>
              {shown.map((uri, i) =>
                uri ? (
                  <Image key={i} source={{ uri: `file://${uri}` }} contentFit="cover" style={styles.stripTile} />
                ) : (
                  <View key={i} style={styles.stripTile} />
                ),
              )}
              <View pointerEvents="none" style={[styles.pick, { width: pickWidth, left: share * (strip - pickWidth) }]} />
            </View>
            <View style={styles.picks}>
              <Sparkles size={14} color={color.accent} />
              <Text style={styles.picksLabel}>AI picks</Text>
              {running(pickJob) ? (
                <>
                  <Text numberOfLines={1} style={[styles.picksLabel, { flex: 1 }]}>
                    {pickJob?.phase} · {Math.round((pickJob?.progress ?? 0) * 100)} %
                  </Text>
                  <Pressable accessibilityRole="button" accessibilityLabel="Stop picking frames" hitSlop={8} onPress={() => stop(pickJob)}>
                    <Text style={styles.pillStop}>Stop</Text>
                  </Pressable>
                </>
              ) : picks.length ? (
                <ScrollView horizontal showsHorizontalScrollIndicator={false} contentContainerStyle={styles.chips}>
                  {picks.map((c) => (
                    <Pressable
                      key={c.timeUs}
                      accessibilityRole="button"
                      accessibilityLabel={`Frame at ${time(c.timeUs, true)}`}
                      accessibilityState={{ selected: c.timeUs === draft.timeUs }}
                      onPress={() => change({ timeUs: c.timeUs })}>
                      <Image
                        source={{ uri: `file://${c.still}` }}
                        contentFit="cover"
                        style={[
                          styles.pickThumb,
                          { aspectRatio: project.canvas.width / project.canvas.height },
                          c.timeUs === draft.timeUs && styles.pickThumbOn,
                        ]}
                      />
                    </Pressable>
                  ))}
                </ScrollView>
              ) : (
                <Pressable accessibilityRole="button" onPress={pick} style={styles.chip}>
                  <Text style={styles.chipLabel}>Pick for me</Text>
                </Pressable>
              )}
            </View>
            <Button
              kind="raised"
              height={44}
              Icon={WandSparkles}
              label="Make it with AI"
              reason={lock}
              onPress={() => {
                router.back();
                makeCover().catch((e) => useEngine.setState({ error: message(e) }));
              }}
            />
          </View>
        )}
      </View>
      <View style={[styles.toolbar, { paddingBottom: Math.max(insets.bottom, 8) }]}>
        <ToolButton
          Icon={Type}
          label="Text"
          on={tool === 'text'}
          onPress={() => (draft.texts.length ? setTool(tool === 'text' ? null : 'text') : addText())}
        />
        <ToolButton
          Icon={PaintBucket}
          label="Background"
          on={tool === 'background'}
          onPress={() => setTool(tool === 'background' ? null : 'background')}
        />
      </View>
    </View>
  );
}

function ToolButton({ Icon, label, on, onPress }: { Icon: LucideIcon; label: string; on: boolean; onPress: () => void }) {
  return (
    <Pressable accessibilityRole="button" accessibilityState={{ selected: on }} onPress={onPress} style={styles.tool}>
      <Icon size={22} color={on ? color.accent : color.fg} />
      <Text style={[styles.toolLabel, on && { color: color.accent }]}>{label}</Text>
    </Pressable>
  );
}

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: color.bg },
  top: { flexDirection: 'row', alignItems: 'center', gap: 10, paddingHorizontal: 16, paddingBottom: 8 },
  save: { paddingHorizontal: 18 },
  stage: { flex: 1, backgroundColor: '#000', padding: 12, alignItems: 'center', justifyContent: 'center' },
  person: { position: 'absolute', left: 10, bottom: 12, gap: 6, alignItems: 'flex-start' },
  pill: {
    height: 26,
    borderRadius: 13,
    paddingHorizontal: 10,
    gap: 6,
    flexDirection: 'row',
    alignItems: 'center',
    backgroundColor: '#1c1c20d0',
  },
  pillLabel: { color: color.fg, fontFamily: font.medium, fontSize: 11 },
  pillStop: { color: color.accent, fontFamily: font.semibold, fontSize: 11 },
  mini: { width: 26, height: 16, borderRadius: 8, padding: 2, backgroundColor: color.raised },
  miniOn: { backgroundColor: color.ok, alignItems: 'flex-end' },
  miniKnob: { width: 12, height: 12, borderRadius: 6, backgroundColor: '#fff' },
  picks: { height: 48, flexDirection: 'row', alignItems: 'center', gap: 8 },
  picksLabel: { color: color.muted, fontFamily: font.medium, fontSize: 12 },
  pickThumb: { height: 48, borderRadius: 6, borderWidth: 2, borderColor: 'transparent', backgroundColor: color.raised },
  pickThumbOn: { borderColor: '#fff' },
  option: { color: color.fg, fontFamily: font.regular, fontSize: 13 },
  error: {
    position: 'absolute',
    bottom: 12,
    left: 16,
    right: 16,
    color: color.muted,
    fontFamily: font.regular,
    fontSize: 12,
    textAlign: 'center',
  },
  panel: {
    backgroundColor: color.panel,
    borderTopWidth: 1,
    borderTopColor: color.rim,
    paddingTop: 12,
    paddingHorizontal: 16,
    gap: 12,
  },
  section: { gap: 12 },
  heading: { color: color.fg, fontFamily: font.semibold, fontSize: 13 },
  frameHead: { flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center' },
  frameTime: { color: color.muted, fontFamily: font.mono, fontSize: 12 },
  strip: { height: 44, flexDirection: 'row', gap: 1, borderRadius: 8, overflow: 'hidden' },
  stripTile: { flex: 1, height: 44, backgroundColor: color.raised },
  pick: { position: 'absolute', top: 0, height: 44, borderRadius: 6, borderWidth: 2, borderColor: '#fff' },
  chips: { gap: 8 },
  chip: {
    height: 32,
    minWidth: 32,
    paddingHorizontal: 12,
    borderRadius: 16,
    backgroundColor: color.raised,
    justifyContent: 'center',
    alignItems: 'center',
  },
  chipOn: { backgroundColor: '#2997ff26' },
  chipLabel: { color: color.fg, fontFamily: font.medium, fontSize: 12, maxWidth: 140 },
  field: {
    height: 38,
    borderRadius: 10,
    backgroundColor: color.raised,
    paddingHorizontal: 12,
    color: color.fg,
    fontFamily: font.regular,
    fontSize: 15,
  },
  swatches: { flexDirection: 'row', gap: 8 },
  swatch: { width: 36, height: 36, borderRadius: 18, borderWidth: 2, borderColor: 'transparent', padding: 3 },
  swatchOn: { borderColor: color.accent },
  swatchFill: { flex: 1, borderRadius: 14, borderWidth: StyleSheet.hairlineWidth, borderColor: '#ffffff40' },
  toolbar: { flexDirection: 'row', justifyContent: 'space-around', backgroundColor: color.panel, paddingTop: 8, paddingHorizontal: 8 },
  tool: { width: 76, alignItems: 'center', gap: 5, paddingVertical: 6 },
  toolLabel: { color: color.muted, fontFamily: font.medium, fontSize: 11 },
});
