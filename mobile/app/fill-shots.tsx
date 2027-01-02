import { Image } from 'expo-image';
import { useLocalSearchParams, useRouter } from 'expo-router';
import { Folder, Images, Plus, VolumeX, X } from 'lucide-react-native';
import { useEffect, useEffectEvent, useRef, useState, type ComponentRef } from 'react';
import { ActivityIndicator, Pressable, ScrollView, StyleSheet, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { emptyShots, fillsShot } from '../../src/lib/shots';
import type { TemplateInfo } from '../../src/lib/types';
import { LibraryGrid, fromAsset, usePhotoLibrary, type Pick } from '../src/components/PhotoLibrary';
import { ImportProgress } from '../src/components/ProgressRow';
import { newAssets, probe } from '../src/editor/panels/Media';
import { changeSong, heardSongs, useMissingSongs } from '../src/editor/songs';
import { select, useLock } from '../src/editor/state';
import { edit, fail, leaveWork, result, seek, useEngine } from '../src/engine';
import { Import, Stopped, type Progress } from '../src/importMedia';
import { Region, libraryOf, useRoom, useWhole } from '../src/layout';
import { discardProject, joinShownCollection } from '../src/library';
import { say, sayWhy } from '../src/Messages';
import { teams } from '../src/teams';
import { shotsText } from '../src/team/TemplateCard';
import { lacking, startFrom } from '../src/team/templates';
import { counted } from '../src/team/words';
import { FIXED_TEXT, color, font, time } from '../src/theme';
import { Button, GlassButton, NavBar } from '../src/ui';

type Shot = { name: string; durationUs: number };

/** The shortest video that fills a shot, at half speed. */
const leastUs = (shot: Shot) => shot.durationUs / 2;
const seconds = (us: number) => `${(us / 1e6).toFixed(us < 10e6 ? 1 : 0).replace(/\.0$/, '')} s`;
const fits = (pick: Pick, shot: Shot) => pick.kind === 'image' || pick.durationUs >= leastUs(shot);

/** What was picked for the screen, whose files wait in Nuzky's folder until the project names them. */
const NO_FILES = () => ({ running: null as Import | null, waiting: [] as Import[], closed: false, made: null as string | null });

/**
 * Puts videos and photos in the empty shots: of a template a video is being started from, or of the open project. A tap
 * puts one in the shot marked as next, and the project is made once the button is pressed, or its song is changed.
 */
export default function FillShots() {
  const insets = useSafeAreaInsets();
  const router = useRouter();
  /** The library's page; the shots then have the right one. */
  const whole = useWhole();
  const split = libraryOf(whole);
  const page = split?.page ?? null;
  const lying = whole.layout === 'sideways';
  const room = useRoom().width;
  const width = split ? room - split.rest.paddingLeft - split.rest.paddingRight + 40 : room;
  const params = useLocalSearchParams<{ template?: string; team?: string; clip?: string }>();
  const project = useEngine((s) => s.snapshot?.project);
  const lock = useLock();
  const library = usePhotoLibrary();
  const [template, setTemplate] = useState<TemplateInfo | null>(null);
  /** The project whose shots these are is open: the one the screen came from, or the one made from the template by now. */
  const [ready, setReady] = useState(!params.template);
  const [shots, setShots] = useState<Shot[] | null>(() =>
    params.template || !project ? null : emptyShots(project).map(({ asset, clip }) => ({ name: asset.name, durationUs: clip.durationUs })),
  );
  const [picks, setPicks] = useState<(Pick | null)[]>([]);
  const [at, setAt] = useState(() => (project && params.clip ? Math.max(0, emptyShots(project).findIndex((s) => s.clip.id === params.clip)) : 0));
  const [progress, setProgress] = useState<Progress | null>(null);
  const [working, setWorking] = useState<'making' | 'picking' | null>(null);
  const files = useRef(NO_FILES()).current;
  const strip = useRef<ComponentRef<typeof ScrollView>>(null);
  const missing = useMissingSongs();
  const songs = ready ? (project ? heardSongs(project, missing) : []) : (template?.songs ?? []).filter((song) => !song.here);
  const busy = working !== null || progress !== null;

  const { template: id, team } = params;
  const leave = useEffectEvent(() => (router.canGoBack() ? router.back() : router.replace('/')));
  const nowhere = !id && !shots;
  useEffect(() => {
    if (nowhere) leave();
  }, [nowhere]);
  useEffect(() => {
    if (!id) return;
    const read = team ? teams.templates(team) : result<TemplateInfo[]>('templates');
    read.then(
      (all) => {
        const found = all.find((t) => t.id === id);
        if (!found) {
          sayWhy('That template is no longer there.');
          return leave();
        }
        setTemplate(found);
        setShots(found.shots.map(({ name, durationUs }) => ({ name, durationUs })));
      },
      (e) => {
        fail(e);
        leave();
      },
    );
  }, [id, team]);

  useEffect(() => {
    files.closed = false;
    return () => {
      files.closed = true;
      files.running?.stop();
      for (const waiting of files.waiting) waiting.discard();
      if (files.made) discardProject(files.made).catch(() => {});
    };
  }, [files]);

  const upright = !!page;
  useEffect(() => {
    if (upright) strip.current?.scrollTo({ y: Math.max(0, Math.floor(at / ACROSS) - 1) * SHOT, animated: true });
    else strip.current?.scrollTo({ x: Math.max(0, at - 1) * ((width - 40) / ACROSS), animated: true });
  }, [at, width, upright]);

  const next = shots?.[at];
  const filled = shots?.filter((_, i) => picks[i]).length ?? 0;
  const left = (shots?.length ?? 0) - filled;

  /** The next empty shot after `from`, round to the start; the last one filled when none is left. */
  const after = (from: number, now: (Pick | null)[]) => {
    const all = shots ?? [];
    for (let i = 1; i <= all.length; i++) if (!now[(from + i) % all.length]) return (from + i) % all.length;
    return from;
  };

  const put = (pick: Pick) => {
    const there = picks.findIndex((p) => p?.key === pick.key);
    if (there >= 0) {
      setPicks((all) => all.map((p, i) => (i === there ? null : p)));
      return setAt(there);
    }
    if (!next) return;
    if (pick.kind === 'audio') return sayWhy('A shot takes a video or a photo.');
    if (!fits(pick, next)) return sayWhy(`${next.name} needs at least ${seconds(leastUs(next))}, and this video has ${seconds(pick.durationUs)}.`);
    const now = Array.from({ length: shots!.length }, (_, i) => (i === at ? pick : (picks[i] ?? null)));
    setPicks(now);
    setAt(after(at, now));
  };

  /** Lets `copy` bring files in with the button as its progress; answers their paths, or null when it was stopped or failed. */
  const bringIn = async (copy: (running: Import) => Promise<string[]>) => {
    const running = new Import();
    files.running = running;
    try {
      const paths = await copy(running);
      if (files.closed) throw new Stopped();
      files.waiting.push(running);
      return paths;
    } catch (e) {
      running.discard();
      if (!(e instanceof Stopped)) fail(e);
      return null;
    } finally {
      files.running = null;
      setProgress(null);
    }
  };

  const pickElsewhere = async (from: 'pickPhotos' | 'pickFiles') => {
    if (busy) return;
    setWorking('picking');
    try {
      const paths = await bringIn((running) => running[from](setProgress));
      if (!paths?.length) return;
      const brought = (await Promise.all((await probe(paths)).map(fromAsset))).filter((p) => p.kind !== 'audio');
      let [now, to] = [Array.from({ length: shots!.length }, (_, i) => picks[i] ?? null), at];
      const short = brought.filter((pick) => {
        const place = [...shots!.keys()].map((i) => (to + i) % shots!.length).find((i) => !now[i] && fits(pick, shots![i]));
        if (place === undefined) return true;
        now = now.map((p, i) => (i === place ? pick : p));
        to = after(place, now);
        return false;
      });
      setPicks(now);
      setAt(to);
      if (short.length > 0) say(now.every(Boolean) ? 'Every shot is filled, so the rest stays out.' : `${counted(short.length, 'video')} ${short.length === 1 ? 'is' : 'are'} too short for the shots left.`);
    } catch (e) {
      fail(e);
    } finally {
      setWorking(null);
    }
  };

  /** Makes the project of the template and opens it, once. */
  const make = async () => {
    if (ready || !template) return;
    const path = await startFrom(template, () => !files.closed);
    if (!path) return;
    files.made = path;
    await joinShownCollection(path).catch(fail);
    setReady(true);
  };

  const change = async () => {
    if (busy) return;
    setWorking('making');
    try {
      await make();
      if (!files.closed) await changeSong(router);
    } catch (e) {
      if (String(e) !== 'Error') fail(e);
    } finally {
      setWorking(null);
    }
  };

  const done = async () => {
    if (busy || !shots) return;
    setWorking('making');
    try {
      if (!ready) await leaveWork();
    } catch {
      return setWorking(null);
    }
    const copied = picks.filter((p) => p && !p.path) as Pick[];
    const copies = copied.length > 0 ? await bringIn((running) => running.run(copied.map((p) => p.source), setProgress)) : [];
    if (!copies) return setWorking(null);
    try {
      await make();
      if (files.closed) return;
      const paths = picks.map((p) => p && (p.path ?? copies[copied.indexOf(p)]));
      const chosen = paths.flatMap((path) => path ?? []);
      const assets = chosen.length > 0 ? await probe(chosen) : [];
      if (files.closed) return;
      const now = useEngine.getState().snapshot!.project;
      const places = emptyShots(now);
      const cmds: object[] = [];
      const short: string[] = [];
      paths.forEach((path, i) => {
        const asset = path && assets.find((a) => a.path === path || a.path.endsWith(path.split('/').slice(-2).join('/')));
        const shot = places[i];
        if (!asset || !shot) return;
        if (fillsShot(asset, shot)) cmds.push({ type: 'replaceClip', clipId: shot.clip.id, assetId: asset.id });
        else short.push(asset.name);
      });
      // From here on closing the screen throws away neither the files, which the project names, nor the project made.
      const brought = files.waiting.splice(0);
      const { made } = files;
      files.made = null;
      const after = await (cmds.length > 0 ? edit([...newAssets(now, assets), ...cmds]) : Promise.resolve(useEngine.getState().snapshot!)).catch((e) => {
        if (files.closed) {
          for (const waiting of brought) waiting.discard();
          if (made) discardProject(made).catch(() => {});
        } else {
          files.waiting.push(...brought);
          files.made = made;
        }
        throw e;
      });
      for (const waiting of brought) waiting.done();
      if (files.closed) return;
      select(null);
      // The first shot still empty, else the moment of the card's picture, where the template's title shows.
      const waits = emptyShots(after.project)[0];
      if (waits) seek(waits.clip.startUs);
      else if (template) seek(Math.round(Math.min(template.durationUs / 10, 1_500_000)));
      router.dismiss();
      if (params.template) router.navigate('/editor');
      const lines = [...(short.length > 0 ? [`${short.join(', ')} ${short.length === 1 ? 'was' : 'were'} too short.`] : []), ...(template ? lacking(template) : [])];
      if (lines.length > 0) say(lines.join(' '));
    } catch (e) {
      if (files.closed) return;
      fail(e);
      setWorking(null);
    }
  };

  const title = template?.name ?? project?.name ?? '';
  const reason = !params.template && lock ? lock : null;
  const nothing = filled === 0 ? 'Choose a video or photo first.' : null;
  const [song] = songs;
  const beside = lying || width >= 360;
  const tile = Math.floor((width - 40 - (ACROSS - 1) * GAP) / (!page && shots && shots.length > ACROSS ? ACROSS + 0.35 : ACROSS));
  return (
    <View style={[styles.screen, { paddingTop: insets.top }, split?.rest]}>
      <NavBar
        left={<GlassButton Icon={X} label="Close" onPress={() => router.back()} />}
        title={title}
        subtitle={template ? shotsText(template) : shots ? `${counted(shots.length, 'empty shot')}` : undefined}
        right={
          library.sees ? (
            <>
              <GlassButton Icon={Images} label="Choose an album" onPress={library.chooseAlbum} />
              {page && <GlassButton Icon={Folder} label="Import from Files" disabled={busy || !shots} onPress={() => void pickElsewhere('pickFiles')} />}
            </>
          ) : undefined
        }
        style={[styles.bar, page && styles.barBeside, lying && styles.barLying]}
      />
      <Region frame={page}>
      <LibraryGrid
        library={library}
        busy={busy || !shots}
        orderOf={(key) => picks.findIndex((p) => p?.key === key)}
        noteOf={(pick) => (next && !fits(pick, next) ? 'Too short' : null)}
        onPick={put}
        onFiles={() => void pickElsewhere('pickFiles')}
        onPhotos={() => void pickElsewhere('pickPhotos')}
        alone={!!page}
      />
      </Region>
      <View style={[styles.panel, { paddingBottom: Math.max(insets.bottom, 20) }, page && styles.panelBeside, lying && { paddingBottom: insets.bottom }]}>
        {!shots ? (
          <ActivityIndicator accessibilityLabel="Opening the template" color={color.muted} style={styles.opening} />
        ) : shots.length === 0 ? (
          <Text style={styles.next}>This template has no empty shots</Text>
        ) : (
          <>
            <View style={styles.head}>
              <Text accessibilityRole="header" accessibilityLiveRegion="polite" numberOfLines={2} maxFontSizeMultiplier={FIXED_TEXT} style={styles.next}>
                {left === 0 ? 'Every shot is filled' : `Next: ${next?.name}`}
              </Text>
              <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.count}>
                {filled} of {shots.length}
              </Text>
            </View>
            <ScrollView
              ref={strip}
              horizontal={!page}
              showsHorizontalScrollIndicator={false}
              style={page ? styles.flex : styles.strip}
              contentContainerStyle={[styles.shots, page && styles.shotsBeside]}>
              {shots.map((shot, i) => {
                const pick = picks[i];
                const on = i === at && left > 0;
                return (
                  <Pressable
                    key={i}
                    accessibilityRole="button"
                    accessibilityLabel={`Shot ${i + 1}, ${shot.name}, ${time(shot.durationUs)}`}
                    accessibilityHint={pick ? 'Chooses another video for it' : 'Chooses its video next'}
                    accessibilityState={{ selected: on }}
                    disabled={busy}
                    onPress={() => {
                      if (pick) setPicks((all) => all.map((p, k) => (k === i ? null : p)));
                      setAt(i);
                    }}
                    style={[styles.shot, { width: tile }]}>
                    <View style={[styles.place, !pick && styles.empty, on && styles.on]}>
                      {pick?.picture ? (
                        <Image source={{ uri: pick.picture }} contentFit="cover" recyclingKey={pick.key} style={StyleSheet.absoluteFill} />
                      ) : (
                        <Plus size={20} color={on ? color.accent : color.muted} />
                      )}
                      <View style={styles.length}>
                        <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.lengthLabel}>
                          {time(shot.durationUs)}
                        </Text>
                      </View>
                    </View>
                    <Text numberOfLines={2} maxFontSizeMultiplier={FIXED_TEXT} style={[styles.name, !pick && !on && styles.quiet]}>
                      {shot.name}
                    </Text>
                  </Pressable>
                );
              })}
            </ScrollView>
          </>
        )}
        {song && (
          <View style={styles.song}>
            <VolumeX size={18} color={color.warn} />
            <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.songText}>{song.title} is from YouTube, so it&apos;s silent on the phone</Text>
            <Pressable accessibilityRole="button" accessibilityLabel="Change the music" hitSlop={12} disabled={busy} onPress={() => void change()}>
              <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.link}>Change</Text>
            </Pressable>
          </View>
        )}
        {progress ? (
          <ImportProgress progress={progress} onCancel={() => files.running?.stop()} />
        ) : params.template && shots && left > 0 ? (
          <View style={[styles.buttons, !beside && styles.stacked]}>
            <Button kind="raised" label={working ? 'Opening…' : 'Fill the rest later'} disabled={busy} onPress={() => void done()} style={beside && styles.half} />
            <Button label={`Add ${counted(left, filled > 0 ? 'more shot' : 'shot')}`} reason={`Choose ${left === 1 ? 'a video' : 'videos'} for the ${left === 1 ? 'last shot' : 'shots'} above, or fill the rest later.`} onPress={() => {}} style={beside && styles.half} />
          </View>
        ) : (
          <Button
            label={working === 'making' ? 'Making it…' : working ? 'Getting them…' : params.template ? 'Make video' : filled > 0 ? `Fill ${counted(filled, 'shot')}` : 'Fill the shots'}
            disabled={busy || !shots}
            reason={reason ?? (params.template ? null : nothing)}
            onPress={() => void done()}
          />
        )}
      </View>
    </View>
  );
}

/** How many shots stand side by side; more are leafed through, the next one looking out from behind the edge. */
const ACROSS = 4;
const GAP = 10;
/** The height of a row of shots that stand under one another. */
const SHOT = 143;
const tabular = { fontVariant: ['tabular-nums' as const] };

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: color.bg },
  bar: { paddingBottom: 8 },
  panel: {
    backgroundColor: color.panel,
    borderTopLeftRadius: 28,
    borderTopRightRadius: 28,
    borderTopWidth: 1,
    borderColor: color.hairline,
    paddingTop: 18,
    paddingHorizontal: 20,
    gap: 16,
  },
  barBeside: { minHeight: 44, paddingHorizontal: 0 },
  barLying: { minHeight: 52, paddingBottom: 0 },
  panelBeside: { flex: 1, justifyContent: 'space-between', backgroundColor: 'transparent', borderTopWidth: 0, paddingTop: 6, paddingHorizontal: 0, paddingBottom: 41 },
  flex: { flex: 1 },
  shotsBeside: { flexDirection: 'row', flexWrap: 'wrap', paddingHorizontal: 0, rowGap: 14 },
  opening: { height: 120 },
  head: { flexDirection: 'row', alignItems: 'baseline', justifyContent: 'space-between', gap: 12 },
  next: { flexShrink: 1, color: color.fg, fontFamily: font.semibold, fontSize: 17 },
  count: { color: color.muted, fontFamily: font.regular, fontSize: 13, ...tabular },
  strip: { marginHorizontal: -20 },
  shots: { paddingHorizontal: 20, gap: GAP },
  shot: { gap: 7 },
  place: { height: 92, borderRadius: 12, overflow: 'hidden', alignItems: 'center', justifyContent: 'center', backgroundColor: color.raised },
  empty: { backgroundColor: 'transparent', borderWidth: 1, borderStyle: 'dashed', borderColor: '#ffffff4d' },
  on: { borderStyle: 'solid', borderWidth: 1.5, borderColor: color.accent, backgroundColor: color.accentTint },
  length: { position: 'absolute', right: 5, bottom: 5, borderRadius: 6, paddingHorizontal: 6, paddingVertical: 2, backgroundColor: '#000000a0' },
  lengthLabel: { color: '#fff', fontFamily: font.semibold, fontSize: 11, ...tabular },
  name: { color: color.fg, fontFamily: font.regular, fontSize: 12, lineHeight: 15 },
  quiet: { color: color.muted },
  song: { flexDirection: 'row', alignItems: 'center', gap: 12, minHeight: 52, borderRadius: 14, paddingVertical: 8, paddingHorizontal: 14, backgroundColor: '#ffffff0d' },
  songText: { flex: 1, color: color.fg, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
  link: { color: color.accent, fontFamily: font.semibold, fontSize: 14 },
  buttons: { flexDirection: 'row', gap: 10 },
  stacked: { flexDirection: 'column' },
  half: { flex: 1, paddingHorizontal: 12 },
});
