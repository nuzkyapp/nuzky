import type { ReactNode } from 'react';
import { Platform, StyleSheet, View } from 'react-native';
import { SafeAreaInsetsContext, type EdgeInsets } from 'react-native-safe-area-context';

import { Preview } from '../engine';
import { useWhole } from '../layout';
import { Rail } from '../Rail';
import { color } from '../theme';
import type { Project } from '../types';
import { OpenTool } from './OpenTool';
import { ScriptBeside, ScriptToRead, VoiceoverGuard } from './panels/Voiceover';
import { Strip } from './panels/Transcript';
import type { Places, Rect } from './places';
import { PreviewButtonsApart } from './PreviewButtons';
import { BottomTools, MORE_TOOLS, MorePanel, SideTools } from './SideTools';
import { AROUND_PANEL, EditorWidth, PanelSlot, type Item } from './state';
import { SilentSong } from './TeamBar';
import type { MissingSong } from '../../../src/lib/types';

type Props = {
  project: Project;
  places: Places;
  /** The open panel, or the one that stands there while none is open; null where there is none. */
  panel: string | null;
  /** What the tools at the edge mark as open. */
  marked: string | null;
  item: Item | null;
  picking: boolean;
  silent: MissingSong | null;
  /** The video with what lies over it, in its room. */
  video: ReactNode;
  title: ReactNode;
  transport: ReactNode;
  timeline: (bottomInset: number, strip?: number) => ReactNode;
  back: ReactNode;
  exportButton: ReactNode;
  /** Back and Export with its name, over the video of a tall window. */
  bar: { back: ReactNode; exportButton: ReactNode };
  onFull: () => void;
};

/** How tall the clips of the strip over a panel are. */
const STRIP_CLIPS = 22;
const ANDROID = Platform.OS === 'android';
const NO_INSETS: EdgeInsets = { top: 0, right: 0, bottom: 0, left: 0 };

/**
 * The editor with its controls at the edge or over two pages. Every part keeps its place in the tree and only its frame
 * changes, so opening, folding or turning the phone mounts nothing anew: a panel keeps its tab, a text its typed words and a
 * voiceover its take.
 */
export function PagedEditor(props: Props) {
  const { project, places, panel, marked, item, picking, video, title, transport, timeline, onFull } = props;
  const { height, insets, layout, width } = useWhole();
  const { buttons, dock, film } = places;
  const stacked = layout === 'stacked';
  /** Panels of the whole video that are there also while a clip is selected. */
  const ofWhole = panel === 'ai' || panel === 'project';
  const tools = { project, item, picking, panel: marked };
  return (
    <View style={styles.screen}>
      <View pointerEvents="none" style={[styles.ambient, { height: places.timeline && !places.timeline.strip ? places.timeline.top : height }]}>
        <Preview ambient style={StyleSheet.absoluteFill} />
        <View style={styles.ambientFade} />
      </View>
      {places.page && places.panel && <View style={[styles.page, { left: places.panel.left, width: width - places.panel.left }]} />}
      <View key="video" style={at(places.video)}>
        {video}
      </View>
      {places.title && (
        <View key="title" style={[at(places.title), styles.title, places.title.middle && styles.titleMiddle]}>
          {title}
        </View>
      )}
      {buttons && buttons.kind !== 'beside' && (
        <View
          key="buttons"
          pointerEvents="box-none"
          style={buttons.kind === 'row' ? [at(buttons), styles.buttonRow] : [styles.buttonColumn, { left: buttons.left, bottom: buttons.bottom }]}>
          <PreviewButtonsApart project={project} column={buttons.kind === 'column'} few={buttons.kind === 'row' && !!places.transport && buttons.top === places.transport.top && !stacked} onFull={onFull} />
        </View>
      )}
      {film && (
        <View key="film" style={at(film)}>
          <Strip project={project} bare />
        </View>
      )}
      {places.transport && (
        <View key="transport" pointerEvents="box-none" style={at(places.transport)}>
          <EditorWidth value={places.transport.width + AROUND_PANEL}>{transport}</EditorWidth>
        </View>
      )}
      {places.timeline && (
        <View key="timeline" style={[at(places.timeline), styles.timeline]}>
          <EditorWidth value={places.timeline.width}>
            {timeline(dock && !places.timeline.strip ? height - dock.top + 8 : 0, places.timeline.strip ? STRIP_CLIPS : undefined)}
          </EditorWidth>
        </View>
      )}
      {places.script && (
        <View key="script" style={at(places.script)}>
          <ScriptToRead script={project.script ?? ''} />
        </View>
      )}
      {stacked ? (
        <>
          <View pointerEvents="box-none" style={[styles.bar, ANDROID && { top: insets.top + 8 }]}>
            {props.bar.back}
            <View style={{ marginLeft: 'auto', marginRight: STATUS }}>{props.bar.exportButton}</View>
          </View>
          {dock && (
            <View style={at(dock)}>
              <BottomTools {...tools} />
            </View>
          )}
        </>
      ) : (
        <Rail low={<SideTools {...tools} />}>
          {props.back}
          {props.exportButton}
        </Rail>
      )}
      <VoiceoverGuard quiet />
      <View key="count" pointerEvents="box-none" style={at(places.video)}>
        <VoiceoverGuard over />
      </View>
      {places.panel && (
        <SafeAreaInsetsContext.Provider key="panel" value={places.page && !ANDROID ? { ...NO_INSETS, bottom: insets.bottom } : NO_INSETS}>
          <ScriptBeside value={!!places.script}>
            <PanelSlot value={{ width: places.panel.width, height: places.panel.height }}>
              <EditorWidth value={places.panel.width + AROUND_PANEL}>
                <View style={[at(places.panel), panel === 'transcript' && !places.page && styles.words, places.page && styles.wordsPage]}>
                  {panel === MORE_TOOLS ? (
                    <MorePanel {...tools} />
                  ) : panel ? (
                    <OpenTool project={project} panel={panel} item={ofWhole ? null : item} picking={picking && !ofWhole} />
                  ) : (
                    props.silent && <SilentSong song={props.silent} />
                  )}
                </View>
              </EditorWidth>
            </PanelSlot>
          </ScriptBeside>
        </SafeAreaInsetsContext.Provider>
      )}
    </View>
  );
}

const at = ({ left, top, width, height }: Rect) => ({ position: 'absolute' as const, left, top, width, height });

/** The room of the system's status bar at the right of a tall window's top. Android's is over the bar. */
const STATUS = ANDROID ? 20 : 140;

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: color.bg },
  ambient: { position: 'absolute', top: 0, left: 0, right: 0, overflow: 'hidden' },
  ambientFade: { ...StyleSheet.absoluteFill, backgroundImage: `linear-gradient(to bottom, ${color.bg}00 35%, ${color.bg} 100%)` },
  page: { position: 'absolute', top: 0, bottom: 0, backgroundColor: color.panel },
  title: { flexDirection: 'row', alignItems: 'center', gap: 8 },
  titleMiddle: { justifyContent: 'center' },
  buttonRow: { flexDirection: 'row', justifyContent: 'space-between' },
  buttonColumn: { position: 'absolute', flexDirection: 'column-reverse' },
  timeline: { overflow: 'hidden' },
  bar: { position: 'absolute', top: 24, left: 20, right: 0, flexDirection: 'row', alignItems: 'center' },
  words: { borderRadius: 28, overflow: 'hidden', backgroundColor: color.panel, borderWidth: 1, borderColor: color.rim },
  wordsPage: { paddingTop: 40, paddingLeft: 3 },
});
