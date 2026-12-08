import { Image } from 'expo-image';
import { useRouter } from 'expo-router';
import { ChevronLeft, PaintBucket, Plus, Type, type LucideIcon } from 'lucide-react-native';
import { useEffect, useState } from 'react';
import { Pressable, ScrollView, StyleSheet, Text, TextInput, View, type GestureResponderEvent } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { KeyboardRoom, LockNote, PanelTabs } from '../src/editor/parts';
import { projectDuration } from '../src/editor/state';
import { useLock, usePresets, type CoverPreset } from '../src/editor/styles';
import { call, edit, latestJob, message, useEngine } from '../src/engine';
import { Glass } from '../src/Glass';
import { color, font, liquidGlass, time } from '../src/theme';
import type { Project } from '../src/types';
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
    style: { ...preset.style, fontSize: Math.round(preset.style.fontSize * k), strokeWidth: preset.style.strokeWidth * k, ...(wide ? { maxWidth: WIDE_TEXT.maxWidth } : {}) },
    transform: { ...FLAT, ...(wide ? { x: WIDE_TEXT.x, y: WIDE_TEXT.y } : { y: format === 'youtube_16x9' ? -0.2 : 0.12 }) },
    behind: false,
  };
}

const PLACES = [
  { label: 'Top', y: -0.3 },
  { label: 'Middle', y: 0 },
  { label: 'Bottom', y: 0.3 },
];

type Tool = 'text' | 'background' | null;

export default function Cover() {
  const router = useRouter();
  const insets = useSafeAreaInsets();
  const project = useEngine((s) => s.snapshot?.project ?? null);
  const playhead = useEngine((s) => s.transport.tUs);
  const thumbsJob = useEngine(latestJob('thumbs'));
  const lock = useLock();
  const covers = usePresets()?.covers ?? [];
  const [format, setFormat] = useState<ThumbnailFormat>('cover_9x16');
  const [drafts, setDrafts] = useState<Partial<Record<ThumbnailFormat, Thumbnail>>>({});
  const [selected, setSelected] = useState(0);
  const [tool, setTool] = useState<Tool>(null);
  const [picture, setPicture] = useState<{ uri: string; width: number; height: number } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [strip, setStrip] = useState(0);

  const draft = project ? (drafts[format] ?? startCover(project, format, playhead)) : null;
  const key = JSON.stringify(draft);

  useEffect(() => {
    if (!draft) return;
    let live = true;
    const timer = setTimeout(() => {
      call<{ path: string; width: number; height: number }>('cover', { thumbnail: draft, width: draft.format === 'cover_9x16' ? 720 : 960 }).then(
        (r) => live && (setPicture({ uri: `file://${r.path}`, width: r.width, height: r.height }), setError(null)),
        (e) => live && setError(message(e)),
      );
    }, 80);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [key]);

  if (!project || !draft) return <View style={styles.screen} />;

  const wide = format === 'youtube_16x9' && vertical(project);
  const change = (next: Partial<Thumbnail>) => setDrafts((d) => ({ ...d, [format]: { ...draft, ...next } }));
  const text = draft.texts[selected] ?? null;
  const changeText = (next: Partial<ThumbnailText>) => change({ texts: draft.texts.map((t, i) => (i === selected ? { ...t, ...next } : t)) });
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

  const duration = Math.max(1, lastFrame(project));
  const thumbs: string[] = thumbsJob?.done && thumbsJob.result ? thumbsJob.result : [];
  const shown = Array.from({ length: 7 }, (_, i) => thumbs[Math.min(thumbs.length - 1, Math.floor(((i + 0.5) / 7) * thumbs.length))]);
  const pickAt = (e: GestureResponderEvent) => {
    const at = Math.max(0, Math.min(1, e.nativeEvent.locationX / Math.max(1, strip)));
    change({ timeUs: Math.round(at * duration) });
  };
  const share = Math.min(1, draft.timeUs / duration);
  const pickWidth = strip / 7;

  return (
    <View style={styles.screen}>
      <View style={[styles.top, { paddingTop: insets.top }]}>
        <Glass radius={18} solid={color.raised}>
          <Pressable accessibilityRole="button" accessibilityLabel="Back to the editor" onPress={() => router.back()} style={styles.round}>
            <ChevronLeft size={20} color={color.fg} />
          </Pressable>
        </Glass>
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
        <Glass radius={18} tint={liquidGlass ? '#0071e3cc' : undefined} solid={color.accentStrong}>
          <Pressable accessibilityRole="button" disabled={!!lock} onPress={save} style={[styles.save, lock && { opacity: 0.4 }]}>
            <Text style={styles.saveLabel}>Save</Text>
          </Pressable>
        </Glass>
      </View>
      <View style={styles.stage}>
        {picture && <Image source={{ uri: picture.uri }} contentFit="contain" style={[styles.cover, { aspectRatio: picture.width / picture.height }]} />}
        {error && <Text style={styles.error}>{error}</Text>}
      </View>
      <View style={[styles.panel, { paddingBottom: tool ? 12 : 8 }]}>
        <LockNote reason={lock} />
        {tool === 'text' ? (
          <View style={styles.section} pointerEvents={lock ? 'none' : 'auto'}>
            <ScrollView horizontal keyboardShouldPersistTaps="handled" showsHorizontalScrollIndicator={false} contentContainerStyle={styles.chips}>
              {draft.texts.map((t, i) => (
                <Pressable key={i} accessibilityRole="button" accessibilityState={{ selected: i === selected }} onPress={() => setSelected(i)} style={[styles.chip, i === selected && styles.chipOn]}>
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
                <ScrollView horizontal keyboardShouldPersistTaps="handled" showsHorizontalScrollIndicator={false} contentContainerStyle={styles.chips}>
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
          </View>
        ) : (
          <View style={styles.section}>
            <View style={styles.frameHead}>
              <Text style={styles.heading}>Frame</Text>
              <Text style={styles.frameTime}>{time(draft.timeUs, true)}</Text>
            </View>
            <View
              style={styles.strip}
              onLayout={(e) => setStrip(e.nativeEvent.layout.width)}
              onStartShouldSetResponder={() => !lock}
              onResponderGrant={pickAt}
              onResponderMove={pickAt}>
              {shown.map((uri, i) => (uri ? <Image key={i} source={{ uri: `file://${uri}` }} contentFit="cover" style={styles.stripTile} /> : <View key={i} style={styles.stripTile} />))}
              <View pointerEvents="none" style={[styles.pick, { width: pickWidth, left: share * (strip - pickWidth) }]} />
            </View>
          </View>
        )}
      </View>
      <View style={[styles.toolbar, { paddingBottom: Math.max(insets.bottom, 8) }]}>
        <ToolButton Icon={Type} label="Text" on={tool === 'text'} onPress={() => (draft.texts.length ? setTool(tool === 'text' ? null : 'text') : addText())} />
        <ToolButton Icon={PaintBucket} label="Background" on={tool === 'background'} onPress={() => setTool(tool === 'background' ? null : 'background')} />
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
  round: { width: 36, height: 36, alignItems: 'center', justifyContent: 'center' },
  save: { height: 36, paddingHorizontal: 16, justifyContent: 'center' },
  saveLabel: { color: '#fff', fontFamily: font.semibold, fontSize: 13 },
  stage: { flex: 1, backgroundColor: '#000', padding: 12, alignItems: 'center', justifyContent: 'center' },
  cover: { maxWidth: '100%', maxHeight: '100%', height: '100%' },
  error: { position: 'absolute', bottom: 12, left: 16, right: 16, color: color.muted, fontFamily: font.regular, fontSize: 12, textAlign: 'center' },
  panel: { backgroundColor: color.panel, borderTopWidth: 1, borderTopColor: color.hairline, paddingTop: 12, paddingHorizontal: 16, gap: 12 },
  section: { gap: 12 },
  heading: { color: color.fg, fontFamily: font.semibold, fontSize: 13 },
  frameHead: { flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center' },
  frameTime: { color: color.muted, fontFamily: font.regular, fontSize: 12, fontVariant: ['tabular-nums'] },
  strip: { height: 44, flexDirection: 'row', gap: 1, borderRadius: 8, overflow: 'hidden' },
  stripTile: { flex: 1, height: 44, backgroundColor: color.raised },
  pick: { position: 'absolute', top: 0, height: 44, borderRadius: 6, borderWidth: 2, borderColor: '#fff' },
  chips: { gap: 8 },
  chip: { height: 32, minWidth: 32, paddingHorizontal: 12, borderRadius: 16, backgroundColor: color.raised, justifyContent: 'center', alignItems: 'center' },
  chipOn: { backgroundColor: '#2997ff26' },
  chipLabel: { color: color.fg, fontFamily: font.medium, fontSize: 12, maxWidth: 140 },
  field: { height: 38, borderRadius: 10, backgroundColor: color.raised, paddingHorizontal: 12, color: color.fg, fontFamily: font.regular, fontSize: 15 },
  swatches: { flexDirection: 'row', gap: 8 },
  swatch: { width: 36, height: 36, borderRadius: 18, borderWidth: 2, borderColor: 'transparent', padding: 3 },
  swatchOn: { borderColor: color.accent },
  swatchFill: { flex: 1, borderRadius: 14, borderWidth: StyleSheet.hairlineWidth, borderColor: '#ffffff40' },
  toolbar: { flexDirection: 'row', justifyContent: 'space-around', backgroundColor: color.panel, paddingTop: 8, paddingHorizontal: 8 },
  tool: { width: 76, alignItems: 'center', gap: 5, paddingVertical: 6 },
  toolLabel: { color: color.muted, fontFamily: font.medium, fontSize: 11 },
});
