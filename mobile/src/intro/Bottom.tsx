import { Captions, ScissorsLineDashed, SquareSplitHorizontal, Trash2, WandSparkles } from 'lucide-react-native';
import { StyleSheet, View } from 'react-native';

import { useAi } from '../ai';
import { AI_EDITING, openPanel } from '../editor/state';
import {
  askForRest,
  chooseStyle,
  closePauses,
  deleteNow,
  deletePause,
  goOn,
  inWords,
  leftOf,
  reviewPauses,
  seconds,
  splitNow,
  stopAi,
  totalUs,
  useIntro,
  type Step,
} from '../intro';
import { useReducedMotion } from '../phone';
import { useSettings } from '../settings';
import type { Project } from '../types';
import { Button } from '../ui';
import { zipMs } from './Lines';
import { BUTTON, DOCK, type Stage } from './layout';
import { Composer, GrowingDock, LanguagePill, SplitButton, StopBlock, StyleRow, type DockTool } from './Parts';
import { Arrive } from './motion';
import { readable, type Waiting } from './words';

/** What stands under the timeline at each step: the tool that makes the next move, and the dock that grows by it. */
export function IntroBottom({
  project,
  step,
  stage,
  width,
  byAi,
  waiting,
}: {
  project: Project;
  step: Step;
  stage: Stage;
  width: number;
  byAi: boolean;
  waiting: Waiting;
}) {
  const still = useReducedMotion();
  const kept = useSettings((s) => s.intro?.kept) ?? NONE;
  const view = useIntro((s) => s.view);
  const chosen = useIntro((s) => s.chosen);
  const held = useIntro((s) => s.held);
  const stopping = useAi((s) => s.stopping !== null);
  const closing = useIntro((s) => s.closing);
  const left = closing ?? leftOf(view, kept);
  const { foot } = stage;
  if (step === 'listening') return <LanguagePill foot={foot} />;
  if (step === 'split' || step === 'none')
    return (
      <View style={[styles.split, { bottom: foot }]}>
        <SplitButton onPress={() => splitNow(step)} />
      </View>
    );
  const why = step === 'working' ? AI_EDITING : null;
  const tools: DockTool[] = [
    { id: 'split', label: 'Split', Icon: SquareSplitHorizontal, why, onPress: () => splitNow(step) },
    {
      id: 'delete',
      label: 'Delete',
      Icon: Trash2,
      why,
      main: step === 'delete',
      onPress: () => (step === 'delete' && left[0] ? deletePause(left[0]) : deleteNow()),
    },
  ];
  const captions = step === 'captions';
  if (step !== 'delete')
    tools.push(
      byAi || step === 'working'
        ? { id: 'ai', label: 'AI', Icon: WandSparkles, on: !captions, onPress: () => openPanel('ai') }
        : { id: 'pauses', label: 'Pauses', Icon: ScissorsLineDashed, on: !captions, onPress: () => captions && reviewPauses() },
    );
  if (captions) tools.push({ id: 'captions', label: 'Captions', Icon: Captions, on: true, onPress: () => {} });
  const overDock = foot + DOCK;
  const coming = !readable(waiting) && held !== 'captions';
  return (
    <>
      {step === 'rest' && byAi && (
        <Composer
          project={project}
          ghosts={left}
          text={left.length === 1 ? 'Cut the last pause' : `Cut the other ${inWords(left.length)} pauses`}
          width={width}
          bottom={overDock + 8}
          busy={false}
          onSend={() => askForRest(left.length === 1 ? 'Cut the last pause' : `Cut the other ${inWords(left.length)} pauses`)}
        />
      )}
      {step === 'rest' && !byAi && (
        <Arrive order={2} style={[styles.button, { bottom: overDock + 16 }]}>
          <Button
            label={
              left.length > 0
                ? `Cut ${left.length} ${left.length === 1 ? 'pause' : 'pauses'}, ${seconds(totalUs(left))}`
                : 'Keep all pauses'
            }
            disabled={held === 'rest'}
            onPress={() => closePauses(still ? 0 : zipMs(left.length))}
          />
        </Arrive>
      )}
      {step === 'working' && <StopBlock bottom={overDock + 6} stopping={stopping} onStop={stopAi} />}
      {captions && (
        <StyleRow
          project={project}
          width={width - 32}
          bottom={overDock + 10 + (coming ? BUTTON + 26 : 0)}
          chosen={chosen}
          busy={waiting.kind === 'making'}
          onPick={chooseStyle}
        />
      )}
      {captions && coming && (
        <Arrive order={3} style={[styles.button, { bottom: overDock + 18 }]}>
          <Button label="Continue" onPress={goOn} />
        </Arrive>
      )}
      <GrowingDock tools={tools} width={width} foot={foot} locked={step === 'working'} />
    </>
  );
}

const NONE: string[] = [];

const styles = StyleSheet.create({
  split: { position: 'absolute', left: 0, right: 0, alignItems: 'center' },
  button: { position: 'absolute', left: 16, right: 16 },
});
