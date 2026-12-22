import { Folder, Images, TriangleAlert } from 'lucide-react-native';
import { useEffect } from 'react';
import { ScrollView, StyleSheet, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { addingText, leftOut, measuredText, type TemplateMode } from '../../../src/lib/styleText';
import type { TemplateView } from '../../../src/lib/types';
import { useLock } from '../editor/state';
import { useEngine } from '../engine';
import { stopCopying, useCopying } from '../picked';
import { openStyle, useStyle } from '../style';
import {
  addToStyle,
  chooseAnother,
  closePreview,
  cutProjectLikeIt,
  measure,
  previewStyle,
  showTemplate,
  stopMeasuring,
  toggleRule,
  useTemplate,
  type Preview,
} from '../template';
import { color, font, gallery } from '../theme';
import { Button, Group, Row } from '../ui';
import { useBack } from '../useBack';
import { Told } from './LearnVideos';
import { ImportProgress, ProgressRow } from './ProgressRow';
import { StyleDiff } from './StyleDiff';

/** Back leaves the preview for the list it was made from, on Android too; answers whether it did. */
export function useLikedBack(mode: TemplateMode, on: boolean) {
  const previewing = useTemplate((s) => s.preview?.mode === mode) && on;
  const back = () => {
    if (previewing) closePreview();
    return previewing;
  };
  useBack(back);
  return back;
}

/** Measures a finished video the user likes and uses what it teaches: for the open project, or in the style. */
export function LikedVideo({ mode }: { mode: TemplateMode }) {
  const view = useTemplate((s) => s.view);
  const preview = useTemplate((s) => (s.preview?.mode === mode ? s.preview : null));
  const measuring = useTemplate((s) => s.measuring);
  const copying = useCopying((s) => s.running !== null);
  useEffect(() => {
    showTemplate(mode);
    return () => showTemplate(null);
  }, [mode]);
  if (measuring !== null || copying || !view) return <Choose mode={mode} />;
  return preview ? <PreviewStep preview={preview} view={view} /> : <Measured mode={mode} view={view} />;
}

/** A video to measure, and while it is copied and measured how far that is. */
function Choose({ mode }: { mode: TemplateMode }) {
  const insets = useSafeAreaInsets();
  const measuring = useTemplate((s) => s.measuring);
  const jobId = useTemplate((s) => s.jobId);
  const job = useEngine((s) => (jobId ? s.jobs[jobId] : undefined));
  const error = useTemplate((s) => s.error);
  const copying = useCopying((s) => s.running !== null);
  const progress = useCopying((s) => s.progress);
  return (
    <>
      <ScrollView style={styles.flex} contentContainerStyle={styles.content}>
        <Text style={styles.text}>
          Nuzky measures how a finished video is cut: its shots, pauses, zooms, captions and music. Nothing of the video itself goes into
          yours.
        </Text>
        {measuring !== null && (
          <Text numberOfLines={2} ellipsizeMode="middle" style={styles.name}>
            {measuring}
          </Text>
        )}
        {error && <Told Icon={TriangleAlert} tint={color.danger} text={error} />}
      </ScrollView>
      <View style={[styles.footer, { paddingBottom: Math.max(insets.bottom, 16) }]}>
        {copying && progress ? (
          <ImportProgress progress={progress} onCancel={stopCopying} />
        ) : measuring !== null ? (
          <ProgressRow label={job?.phase || 'Starting'} part={job?.progress ?? 0} onCancel={stopMeasuring} />
        ) : (
          <>
            <Button Icon={Images} label={`Pick from ${gallery}`} disabled={copying} onPress={() => measure('photos', mode)} />
            <Button kind="raised" Icon={Folder} label="Import from Files" disabled={copying} onPress={() => measure('files', mode)} />
          </>
        )}
      </View>
    </>
  );
}

/** What the video taught, each thing with a switch, and what it could not measure. */
function Measured({ mode, view }: { mode: TemplateMode; view: TemplateView }) {
  const insets = useSafeAreaInsets();
  const leaveOut = useTemplate((s) => s.leaveOut);
  const busy = useTemplate((s) => s.busy);
  const addedAt = useTemplate((s) => s.added);
  const version = useStyle((s) => s.view?.version ?? null);
  const project = useEngine((s) => s.snapshot?.project ?? null);
  const current = project?.template?.name ?? null;
  const lock = useLock();
  const off = leftOut({ leaveOut, view }, mode);
  // Undo or any later change of the style takes it back.
  const added = addedAt?.mode === mode && addedAt.version === version;
  const reason = lock ?? (view.rules.every((r) => off.includes(r.title)) ? 'Turn on at least one thing.' : null);
  const note = added
    ? 'Added to your style.'
    : mode === 'project' && current && current !== view.name
      ? `Replaces ${current} as this project's template.`
      : null;
  return (
    <>
      <ScrollView style={styles.flex} contentContainerStyle={styles.content}>
        <View style={styles.head}>
          <Text numberOfLines={2} ellipsizeMode="middle" accessibilityRole="header" style={styles.name}>
            {view.name}
          </Text>
          <Text style={styles.facts}>{measuredText(view)}</Text>
        </View>
        <Button kind="raised" height={44} label="Choose another video" disabled={busy} onPress={chooseAnother} />
        <Group>
          {view.rules.map((rule) => (
            <Row
              key={rule.title}
              label={rule.title}
              detail={rule.summary}
              toggle={{ value: !off.includes(rule.title), onChange: (on) => toggleRule(rule.title, on, mode) }}
            />
          ))}
        </Group>
        {view.unmeasured.length > 0 && (
          <Group title="Not measured">
            {view.unmeasured.map((gap) => (
              <Row key={gap.title} label={gap.title} detail={gap.why} />
            ))}
          </Group>
        )}
      </ScrollView>
      <View style={[styles.footer, { paddingBottom: Math.max(insets.bottom, 16) }]}>
        {note && <Text style={styles.facts}>{note}</Text>}
        {mode === 'project' && (
          <Button
            label="Use for this project"
            disabled={busy}
            reason={project ? reason : 'Open the project first.'}
            onPress={cutProjectLikeIt}
          />
        )}
        <Button
          kind={mode === 'project' || added ? 'raised' : 'prominent'}
          label="Add to my style"
          disabled={busy}
          reason={reason}
          onPress={() => previewStyle(mode)}
        />
      </View>
    </>
  );
}

/** The style as adding would make it, before it is added. */
function PreviewStep({ preview, view }: { preview: Preview; view: TemplateView }) {
  const insets = useSafeAreaInsets();
  const now = useStyle((s) => s.view?.text ?? null);
  const busy = useTemplate((s) => s.busy);
  const lock = useLock();
  const add = async () => {
    if ((await addToStyle()) && preview.mode === 'style') openStyle();
  };
  const adding = addingText(view, preview);
  return (
    <>
      <StyleDiff then={preview.text} now={now} head={adding} long={adding} />
      <View style={[styles.footer, { paddingBottom: Math.max(insets.bottom, 16) }]}>
        <Button label="Add to my style" disabled={busy} reason={lock} onPress={add} />
      </View>
    </>
  );
}

const styles = StyleSheet.create({
  flex: { flex: 1 },
  content: { padding: 20, gap: 16 },
  text: { color: color.muted, fontFamily: font.regular, fontSize: 15, lineHeight: 21 },
  head: { gap: 2 },
  name: { color: color.fg, fontFamily: font.semibold, fontSize: 17 },
  facts: { color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18, fontVariant: ['tabular-nums'] },
  footer: { paddingTop: 12, paddingHorizontal: 20, gap: 10, borderTopWidth: 1, borderColor: color.hairline },
});
