import { Maximize2, Repeat, SquareDashed, Volume2, VolumeX, type LucideIcon } from 'lucide-react-native';
import type { ReactNode } from 'react';
import { Pressable, StyleSheet, Text, View, type StyleProp, type ViewStyle } from 'react-native';

import { speedLabel } from '../../../src/lib/speeds';
import { Glass } from '../Glass';
import { setSettings, useSettings } from '../settings';
import { color, font } from '../theme';
import type { Project } from '../types';
import { chooseSpeed } from './playback';

/** Where the video sits in the preview's box. */
type Video = { top: number; left: number; right: number };

/** Small beside the video on a phone, 34 on a larger screen and 44 in full screen. */
type ButtonSize = 28 | 34 | 44;

/** A small glass button over or beside the video, 44 pt to press; what it switches is on in `accent`. */
function PreviewButton({
  label,
  Icon,
  text,
  on,
  toggle,
  size,
  onPress,
}: {
  label: string;
  Icon?: LucideIcon;
  /** Shown in place of an icon. */
  text?: string;
  on?: boolean;
  /** It switches something, whose state a screen reader says. */
  toggle?: boolean;
  size: ButtonSize;
  onPress: () => void;
}) {
  const tint = on ? color.accent : color.fg;
  return (
    <Pressable
      accessibilityRole={toggle ? 'switch' : 'button'}
      accessibilityLabel={label}
      accessibilityState={toggle ? { checked: !!on } : undefined}
      onPress={onPress}
      style={styles.target}>
      <View pointerEvents="none">
        <Glass radius={size / 2} solid={size === 44 ? '#1c1c20b8' : undefined}>
          <View style={[styles.face, { height: size, minWidth: size }]}>
            {Icon ? (
              <Icon size={size === 44 ? 18 : size === 34 ? 16 : 14} color={tint} />
            ) : (
              <Text maxFontSizeMultiplier={1} style={[styles.text, size === 44 && styles.textLarge, { color: tint }]}>
                {text}
              </Text>
            )}
          </View>
        </Glass>
      </View>
    </Pressable>
  );
}

export function MuteButton({ size = 28 }: { size?: ButtonSize }) {
  const muted = useSettings((s) => s.previewMuted);
  return (
    <PreviewButton
      toggle
      label="Mute the preview"
      Icon={muted ? VolumeX : Volume2}
      on={muted}
      size={size}
      onPress={() => setSettings({ previewMuted: !muted })}
    />
  );
}

export function SpeedButton({ size = 28 }: { size?: ButtonSize }) {
  const speed = useSettings((s) => s.previewSpeed);
  return (
    <PreviewButton
      label={`Preview speed, ${speedLabel(speed)}`}
      text={speedLabel(speed)}
      on={speed !== 1}
      size={size}
      onPress={chooseSpeed}
    />
  );
}

export function LoopButton({ size = 28 }: { size?: ButtonSize }) {
  const on = useSettings((s) => s.previewLoop);
  return <PreviewButton toggle label="Loop the preview" Icon={Repeat} on={on} size={size} onPress={() => setSettings({ previewLoop: !on })} />;
}

/** Shows what Reels and TikTok cover of a vertical video; other formats have no such button. */
export function SafeZoneButton({ project, size = 28 }: { project: Project; size?: ButtonSize }) {
  const on = useSettings((s) => s.safeZone);
  if (!project.canvas.safeArea) return null;
  return (
    <PreviewButton
      toggle
      label="Reels and TikTok safe zone"
      Icon={SquareDashed}
      on={on}
      size={size}
      onPress={() => setSettings({ safeZone: !on })}
    />
  );
}

function FullButton({ size, onPress }: { size: ButtonSize; onPress: () => void }) {
  return <PreviewButton label="Full screen" Icon={Maximize2} size={size} onPress={onPress} />;
}

/** The preview's own buttons apart from the video: its sound, speed and loop at the start of a row, the safe zone and full
 * screen at its end, or with `column` one over another with the sound the lowest. With `few`, where the row with Play
 * stands between them, only the sound and full screen. */
export function PreviewButtonsApart({ project, column, few, onFull }: { project: Project; column: boolean; few: boolean; onFull: () => void }) {
  const zone = !few && <SafeZoneButton project={project} size={34} />;
  const full = <FullButton size={34} onPress={onFull} />;
  const speed = !few && <SpeedButton size={34} />;
  const loop = !few && <LoopButton size={34} />;
  return (
    <>
      <View style={column ? styles.upwards : styles.group}>
        <MuteButton size={34} />
        {speed}
        {loop}
      </View>
      <View style={column ? styles.upwards : styles.group}>
        {column ? full : zone}
        {column ? zone : full}
      </View>
    </>
  );
}

/**
 * The preview's own buttons in two columns beside the video, over its edges where there is no room beside it: its sound,
 * speed and loop at the left, full screen and the safe zone at the right. Over an open panel only a muted sound says so.
 * `margin` is the room the box leaves at the screen's sides. Where `height` is too low for the three at the left one under
 * another, they stand in more columns away from the video.
 */
export function PreviewButtons({
  project,
  video,
  margin = 0,
  height = Infinity,
  panel,
  size = 28,
  onFull,
}: {
  project: Project;
  video: Video;
  margin?: number;
  height?: number;
  panel: boolean;
  size?: ButtonSize;
  onFull?: () => void;
}) {
  const muted = useSettings((s) => s.previewMuted);
  if (panel && !muted) return null;
  const rows = Math.min(3, Math.max(1, Math.floor((height - video.top) / TARGET)));
  const column = (side: 'left' | 'right', children: ReactNode, abreast = 1) => {
    const apart = video[side] >= TARGET + APART;
    const at: StyleProp<ViewStyle> =
      size === 34
        ? { top: video.top + (apart ? -5 : 3), [side]: video[side] + (apart ? -TARGET - APART : 3) }
        : { top: video.top, [side]: Math.max(-margin, video[side] - abreast * TARGET) };
    return (
      <View pointerEvents="box-none" style={[styles.column, at, abreast > 1 && [styles.abreast, { width: abreast * TARGET }]]}>
        {children}
      </View>
    );
  };
  return (
    <>
      {column(
        'left',
        <>
          <MuteButton size={size} />
          {!panel && <SpeedButton size={size} />}
          {!panel && <LoopButton size={size} />}
        </>,
        panel ? 1 : Math.ceil(3 / rows),
      )}
      {!panel &&
        column(
          'right',
          <>
            {onFull && <FullButton size={size} onPress={onFull} />}
            <SafeZoneButton project={project} size={size} />
          </>,
        )}
    </>
  );
}

/** The parts of a vertical video Reels and TikTok cover with their interface, dimmed, around the free area. It lies over
 * the whole video. */
export function SafeZone({ project: { canvas } }: { project: Project }) {
  const on = useSettings((s) => s.safeZone);
  const area = canvas.safeArea;
  if (!on || !area) return null;
  const across = (v: number): `${number}%` => `${(v / canvas.width) * 100}%`;
  const down = (v: number): `${number}%` => `${(v / canvas.height) * 100}%`;
  const [top, bottom] = [down(area.top), down(canvas.height - area.bottom)];
  const [left, right] = [across(area.left), across(canvas.width - area.right)];
  return (
    <View pointerEvents="none" style={StyleSheet.absoluteFill}>
      <View style={[styles.band, { top: 0, left: 0, right: 0, height: top }]} />
      <View style={[styles.band, { bottom: 0, left: 0, right: 0, height: bottom }]} />
      <View style={[styles.band, { top, bottom, left: 0, width: left }]} />
      <View style={[styles.band, { top, bottom, right: 0, width: right }]} />
      <View style={[styles.free, { top, bottom, left, right }]} />
    </View>
  );
}

const TARGET = 44;
/** How far from the video the larger buttons stand where there is room, otherwise they lie in its corners. */
const APART = 20;

const styles = StyleSheet.create({
  target: { width: TARGET, height: TARGET, alignItems: 'center', justifyContent: 'center' },
  face: { paddingHorizontal: 5, alignItems: 'center', justifyContent: 'center' },
  text: { fontFamily: font.semibold, fontSize: 10, fontVariant: ['tabular-nums'] },
  textLarge: { fontSize: 13 },
  column: { position: 'absolute' },
  abreast: { flexDirection: 'row-reverse', flexWrap: 'wrap' },
  group: { flexDirection: 'row' },
  upwards: { flexDirection: 'column-reverse' },
  band: { position: 'absolute', backgroundColor: '#00000073' },
  free: { position: 'absolute', borderWidth: 1, borderStyle: 'dashed', borderColor: '#f2f2f580' },
});
