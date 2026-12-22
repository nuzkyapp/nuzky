import { useRouter } from 'expo-router';
import { FolderDown, Share as ShareIcon, Sparkles } from 'lucide-react-native';
import { useEffect } from 'react';
import { ActivityIndicator, Pressable, ScrollView, Share, StyleSheet, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { MAX_CHAPTER_TITLE, MIN_CHAPTERS_VIDEO_US, currentChapter, renamed } from '../../../../src/lib/transcript';
import type { PlacedChapter } from '../../../../src/lib/types';
import { prompt } from '../../ActionSheet';
import { aiReady, loadStatus, useAi } from '../../ai';
import { suggestChapters, useChapters } from '../../chapters';
import { edit, message, seek, useEngine } from '../../engine';
import { fileName, saveToFolder } from '../../files';
import { say, sayWhy } from '../../Messages';
import { useOnline } from '../../settings';
import { color, font } from '../../theme';
import { useChapterList } from '../../transcript';
import type { Project } from '../../types';
import { Button } from '../../ui';
import { Action, Actions, Note } from '../parts';
import { projectDuration, useLock } from '../state';

const fail = (e: unknown) => useEngine.setState({ error: message(e) });

/**
 * The chapters YouTube shows for the video: each with its time in the video as it plays now, which moves the playhead
 * there, and its title to change; the list goes out as text for the video's description.
 */
export function ChaptersTab({ project }: { project: Project }) {
  const router = useRouter();
  const insets = useSafeAreaInsets();
  const list = useChapterList();
  const finding = useChapters((s) => s.finding);
  const ready = useAi(aiReady);
  const answering = useAi((s) => !!s.turn);
  const { online } = useOnline();
  const lock = useLock();
  const stored = project.chapters?.length ?? 0;
  const chapters = list?.chapters ?? [];
  const starts = chapters.map((c) => (c.leftOut || c.startUs === null ? Infinity : c.startUs));
  const current = useEngine((s) => currentChapter(starts, s.transport.tUs));

  useEffect(() => {
    loadStatus().catch(() => {});
  }, []);

  const why =
    projectDuration(project) < MIN_CHAPTERS_VIDEO_US
      ? 'YouTube shows chapters only in a video of 30 s or more.'
      : !online
        ? 'You are offline. The AI needs a connection.'
        : (lock ?? (answering ? 'Wait until the AI has answered.' : null));
  const problem = list ? list.problem : 'Wait until the chapters are timed.';
  const save = async () => {
    const saved = await saveToFolder(`${fileName(project.name)}.chapters.txt`, 'text/plain', (file) => file.write(`${list!.text}\n`));
    if (saved) say('Saved the chapters');
  };
  const rename = (i: number) => {
    if (lock) return sayWhy(lock);
    prompt(
      `Chapter ${i + 1}`,
      undefined,
      [
        { text: 'Cancel', style: 'cancel' },
        {
          text: 'Save',
          isPreferred: true,
          onPress: (typed?: string) => {
            const title = (typed ?? '').replace(/\s+/g, ' ').trim().slice(0, MAX_CHAPTER_TITLE);
            const now = useEngine.getState().snapshot?.project.chapters ?? [];
            if (now[i]?.title.trim() !== chapters[i].title) return fail('The chapters changed meanwhile. Change the title again.');
            const next = renamed(
              now,
              now.map((c, j) => (j === i ? title : c.title)),
            );
            if (next) edit([{ type: 'setChapters', chapters: next }]).catch(fail);
          },
        },
      ],
      chapters[i].title,
    );
  };

  if (stored === 0) {
    if (finding)
      return (
        <View style={styles.finding}>
          <ActivityIndicator color={color.muted} />
          <Text style={styles.findingText}>Finding chapters…</Text>
        </View>
      );
    if (!ready) return <Button label="Set up AI to suggest chapters" Icon={Sparkles} onPress={() => router.push('/ai-picker')} />;
    return <Button label="Suggest chapters" Icon={Sparkles} reason={why} onPress={suggestChapters} />;
  }
  if (!list) return <ActivityIndicator color={color.muted} style={styles.loading} />;
  return (
    <>
      <Actions>
        <Action label="Share for YouTube" Icon={ShareIcon} why={problem} onPress={() => Share.share({ message: list.text }).catch(fail)} />
        <Action label="Save as text" Icon={FolderDown} why={problem} onPress={() => save().catch(fail)} />
        {ready && <Action label="Suggest again" Icon={Sparkles} why={why} busy={finding} onPress={suggestChapters} />}
      </Actions>
      {list.problem && <Note text={list.problem} />}
      <ScrollView showsVerticalScrollIndicator={false} contentContainerStyle={{ paddingBottom: insets.bottom + 16 }}>
        {chapters.map((chapter, i) => (
          <ChapterRow key={i} chapter={chapter} current={i === current} onRename={() => rename(i)} />
        ))}
      </ScrollView>
    </>
  );
}

function ChapterRow({ chapter, current, onRename }: { chapter: PlacedChapter; current: boolean; onRename: () => void }) {
  const { title, time, startUs, leftOut } = chapter;
  return (
    <View style={styles.row}>
      <Pressable
        accessibilityRole="button"
        accessibilityLabel={startUs === null ? 'Not in the video' : `Go to ${time}`}
        accessibilityState={{ disabled: startUs === null }}
        disabled={startUs === null}
        onPress={() => startUs !== null && seek(startUs)}
        style={styles.time}>
        <Text style={[styles.timeText, current && styles.timeNow, !!leftOut && startUs !== null && styles.struck]}>{time || '--:--'}</Text>
      </Pressable>
      <Pressable accessibilityRole="button" accessibilityHint="Changes the title" onPress={onRename} style={styles.title}>
        <Text style={[styles.titleText, !!leftOut && styles.titleOut]}>{title}</Text>
        {!!leftOut && <Text style={styles.leftOut}>Left out: {leftOut}</Text>}
      </Pressable>
    </View>
  );
}

const styles = StyleSheet.create({
  finding: { flexDirection: 'row', alignItems: 'center', gap: 10, height: 52 },
  findingText: { color: color.muted, fontFamily: font.regular, fontSize: 14 },
  loading: { marginTop: 24 },
  row: { flexDirection: 'row', alignItems: 'flex-start', gap: 8, borderBottomWidth: 1, borderBottomColor: color.hairline },
  time: { minWidth: 64, minHeight: 44, justifyContent: 'center' },
  timeText: { color: color.muted, fontFamily: font.mono, fontSize: 13 },
  timeNow: { color: color.accent },
  struck: { textDecorationLine: 'line-through' },
  title: { flex: 1, minHeight: 44, justifyContent: 'center', paddingVertical: 8, gap: 2 },
  titleText: { color: color.fg, fontFamily: font.regular, fontSize: 15 },
  titleOut: { color: color.muted },
  leftOut: { color: color.warn, fontFamily: font.regular, fontSize: 12 },
});
