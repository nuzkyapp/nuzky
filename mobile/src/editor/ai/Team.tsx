import { Check, ChevronDown, ChevronRight, CircleAlert, CircleStop, Clock, TriangleAlert, Undo2, Users } from 'lucide-react-native';
import { useEffect, useState, type ReactNode } from 'react';
import { Image, Pressable, StyleSheet, Text, View, useWindowDimensions } from 'react-native';

import {
  AT_WORK,
  memberLine,
  type LooksItem,
  type Member,
  type MemberState,
  type TeamItem,
} from '../../../../src/lib/agentTeam';
import { stopMember, undoRun, useAi, type ChatItem } from '../../ai';
import { message, sessionEpoch, useEngine } from '../../engine';
import { say } from '../../Messages';
import { FIXED_TEXT, color, font } from '../../theme';
import { useLock } from '../state';
import { Answer } from './Answer';
import { Card, CardButton, Changes, Spinner, Steps } from './Cards';
import { compareBlocked, loadStills, openVersions, stillKey, useVersions } from './versions';

const tell = (e: unknown) => useEngine.setState({ error: message(e) });

/** The team at work on the message being answered, or null. */
export const teamAtWork = (s: { items: ChatItem[]; turn: string | null }): TeamItem | null => {
  if (!s.turn) return null;
  const team = s.items.findLast((it) => it.kind === 'team');
  return team?.kind === 'team' && team.endedAt === null ? team : null;
};

/** Those of the team that still work or wait. */
export const atWork = (s: Parameters<typeof teamAtWork>[0]) => teamAtWork(s)?.members.filter((m) => AT_WORK.has(m.state)) ?? [];

function StateIcon({ state, size = 14 }: { state: MemberState; size?: number }) {
  if (state === 'working') return <Spinner size={size} />;
  if (state === 'waiting') return <Clock size={size} color={color.muted} />;
  if (state === 'done') return <Check size={size} color={color.ok} strokeWidth={2.5} />;
  if (state === 'limit') return <TriangleAlert size={size} color={color.warn} />;
  if (state === 'failed') return <CircleAlert size={size} color={color.danger} />;
  return <CircleStop size={size} color={color.muted} />;
}

/** What the tabs' track leaves of the window's width, what a tab takes beside its name and what a letter does. */
const BESIDE_TRACK = 54;
const BESIDE_NAME = 34;
const LETTER = 7.5;

/** The agents at work: a tab each, whose conversation the sheet shows. Names that would not fit are numbers. */
export function TeamTabs({ team, narrow }: { team: TeamItem; narrow: boolean }) {
  const open = useAi((s) => s.member);
  const window = useWindowDimensions().width;
  const needed = team.members.reduce((width, m) => width + BESIDE_NAME + m.name.length * LETTER, 0);
  const named = !narrow && needed <= window - BESIDE_TRACK;
  return (
    <View accessibilityRole="tablist" accessibilityLabel="Agents" style={[styles.tabs, narrow && styles.tabsNarrow]}>
      {team.members.map((m, i) => (
        <Pressable
          key={i}
          accessibilityRole="tab"
          accessibilityLabel={`${m.name}: ${memberLine(m)}`}
          accessibilityState={{ selected: i === open }}
          hitSlop={{ top: 4, bottom: 4 }}
          onPress={() => useAi.setState({ member: i })}
          style={[styles.tab, named && styles.tabNamed, i === open && styles.tabOn]}>
          <StateIcon state={m.state} />
          <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={[styles.tabLabel, i === open && styles.tabLabelOn]}>
            {named ? m.name : i + 1}
          </Text>
        </Pressable>
      ))}
    </View>
  );
}

function MemberItems({ member, collapsed }: { member: Member; collapsed: boolean }) {
  return (
    <>
      {member.items.map((it, i) =>
        it.kind === 'steps' ? (
          <Steps key={i} steps={it.steps} collapsed={collapsed || member.items.slice(i + 1).some((x) => x.kind === 'agent')} />
        ) : (
          <Answer key={i} text={it.text.trim()} />
        ),
      )}
      {member.message && (
        <Text selectable style={styles.muted}>
          {member.message}
        </Text>
      )}
    </>
  );
}

/** The words and steps of the agent whose tab is open, while it works, with a Stop of its own. */
export function MemberView({ team }: { team: TeamItem }) {
  const open = useAi((s) => s.member);
  const stopping = useAi((s) => !!s.stopping);
  const at = team.members[open] ? open : 0;
  const member = team.members[at];
  const working = AT_WORK.has(member.state);
  const last = member.items.at(-1);
  const stepRuns = last?.kind === 'steps' && last.steps.at(-1)?.status === 'running';
  return (
    <View style={styles.member}>
      <View style={styles.memberHead}>
        <Text accessibilityRole="header" numberOfLines={1} style={styles.memberName}>
          {member.name}
        </Text>
        {working && !stopping && (
          <Pressable
            accessibilityRole="button"
            accessibilityLabel={`Stop ${member.name}`}
            accessibilityHint="What it did so far stays, and the others go on"
            onPress={() => stopMember(at)}
            style={styles.memberStop}>
            <CircleStop size={20} color={color.muted} />
          </Pressable>
        )}
      </View>
      <MemberItems member={member} collapsed={false} />
      {!(member.state === 'working' && stepRuns) && (
        <View style={styles.state}>
          <StateIcon state={member.state} />
          <Text accessibilityLiveRegion="polite" style={styles.muted}>
            {member.state === 'working' ? 'Working' : memberLine(member)}
          </Text>
        </View>
      )}
    </View>
  );
}

function Fold({ icon, label, note, open, onPress }: { icon: ReactNode; label: string; note?: string; open: boolean; onPress: () => void }) {
  const Chevron = open ? ChevronDown : ChevronRight;
  return (
    <Pressable accessibilityRole="button" accessibilityState={{ expanded: open }} onPress={onPress} style={styles.fold}>
      {icon}
      <Text numberOfLines={1} style={styles.foldLabel}>
        {label}
      </Text>
      {note && <Text style={styles.muted}>{note}</Text>}
      <Chevron size={16} color={color.subtle} />
    </Pressable>
  );
}

/** What the first agent made for all, as one row while the agents work, which opens it. */
export function SharedPart({ children }: { children: ReactNode }) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <Fold icon={<StateIcon state="done" />} label="Shared by all agents" open={open} onPress={() => setOpen(!open)} />
      {open && children}
    </>
  );
}

const ENDED: Partial<Record<MemberState, string>> = {
  limit: 'Reached a limit',
  failed: 'Error',
  stopped: 'Stopped',
  interrupted: 'Interrupted',
};

/** The agents once they are done: one row, which opens a row each, which opens what it did. */
export function TeamDone({ team }: { team: TeamItem }) {
  const [all, setAll] = useState(false);
  const [open, setOpen] = useState<number | null>(null);
  const cut = team.members.filter((m) => m.state !== 'done').length;
  return (
    <View>
      <Fold
        icon={cut ? <TriangleAlert size={14} color={color.warn} /> : <Users size={14} color={color.muted} />}
        label={`${team.members.length} agents`}
        note={cut ? `${cut} did not finish` : undefined}
        open={all}
        onPress={() => setAll(!all)}
      />
      {all &&
        team.members.map((m, i) => (
          <View key={i} style={styles.done}>
            <Fold
              icon={<StateIcon state={m.state} />}
              label={m.name}
              note={ENDED[m.state]}
              open={open === i}
              onPress={() => setOpen(open === i ? null : i)}
            />
            {open === i && (
              <View style={styles.member}>
                <MemberItems member={m} collapsed />
              </View>
            )}
          </View>
        ))}
    </View>
  );
}

/** A picture of a version in the video's shape, `height` tall; an empty frame until it is drawn. */
export function Still({ version, height }: { version: number; height: number }) {
  const canvas = useEngine((s) => s.snapshot?.project.canvas);
  const uri = useVersions((s) => s.stills[stillKey(version)]);
  const ratio = canvas ? canvas.width / canvas.height : 9 / 16;
  const size = ratio <= 1 ? { height, width: height * ratio } : { height: (height * 0.9) / ratio, width: height * 0.9 };
  return (
    <View style={[styles.still, size]}>
      {uri && <Image source={{ uri }} resizeMode="cover" style={StyleSheet.absoluteFill} />}
    </View>
  );
}

/** The versions the agents made: Compare before one is in the project; after, what it changed, its Undo and the others. */
export function LooksCard({ item, past }: { item: LooksItem; past: boolean }) {
  const working = useAi((s) => !!s.turn);
  const lock = useLock();
  const { looks } = item;
  const used = item.used?.undone ? null : item.used;
  const chosen = looks.find((l) => l.version === used?.version);
  const runId = used?.runId ?? null;
  const newest = useEngine((s) => runId !== null && s.snapshot?.undoRun === runId);
  const [undoing, setUndoing] = useState(false);
  useEffect(() => {
    if (!working && !lock) loadStills(looks, sessionEpoch());
  }, [looks, working, lock]);
  const undo = async () => {
    if (undoing || !runId) return;
    setUndoing(true);
    await undoRun(runId).catch(tell);
    setUndoing(false);
  };
  const others = looks.length - 1;
  const ready = looks.filter((l) => l.finished).length;
  const cut = looks.filter((l) => !l.finished).map((l) => l.name);
  const blocked = compareBlocked({ working, lock });
  const compare = (
    <CardButton
      prominent={!chosen}
      label={looks.length === 1 ? 'Watch' : 'Compare'}
      reason={blocked}
      onPress={() => openVersions(looks, used?.version ?? null)}
    />
  );
  return (
    <Card
      icon={chosen || ready ? <Check size={16} color={color.ok} strokeWidth={2.5} /> : <CircleStop size={16} color={color.muted} />}
      title={chosen ? chosen.name : ready ? versions(ready, 'ready') : versions(looks.length, 'not finished')}
      right={
        chosen && runId && !past ? (
          <CardButton
            label="Undo"
            Icon={Undo2}
            busy={undoing}
            reason={lock ?? (newest ? null : 'Later changes are on top of this. Undo them first.')}
            onPress={undo}
          />
        ) : undefined
      }>
      {chosen && !!used?.changes?.length && <Changes changes={used.changes} past={past} />}
      {(!chosen || others > 0) && (
        <View style={styles.looks}>
          {chosen ? (
            <Text style={[styles.muted, styles.flex]}>
              {others === 1 ? 'The other one is still here' : `The other ${others} are still here`}
            </Text>
          ) : (
            <View style={styles.stills}>
              {looks.map((l) => (
                <Pressable
                  key={l.version}
                  accessibilityRole="button"
                  accessibilityLabel={lookLine(l)}
                  accessibilityHint={blocked ?? 'Plays it'}
                  hitSlop={3}
                  onPress={() => (blocked ? say(blocked) : openVersions(looks, null, l.version))}>
                  <Still version={l.version} height={looks.length > 3 ? 56 : 72} />
                </Pressable>
              ))}
            </View>
          )}
          {compare}
        </View>
      )}
      {!chosen && ready > 0 && cut.length > 0 && <Text style={styles.muted}>{`Not finished: ${cut.join(', ')}`}</Text>}
    </Card>
  );
}

const versions = (n: number, how: string) => (n === 1 ? `1 version is ${how}` : `${n} versions are ${how}`);

export const lookLine = ({ name, about, finished }: LooksItem['looks'][number]) =>
  [name, about, !finished && 'not finished'].filter(Boolean).join(', ');

const styles = StyleSheet.create({
  flex: { flex: 1 },
  muted: { color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
  tabs: { flexDirection: 'row', gap: 2, marginHorizontal: 16, marginTop: 6, padding: 3, borderRadius: 14, backgroundColor: '#ffffff0f' },
  tabsNarrow: { marginHorizontal: 14 },
  tab: {
    flex: 1,
    height: 36,
    borderRadius: 11,
    gap: 6,
    paddingHorizontal: 6,
    flexDirection: 'row',
    alignItems: 'center',
    justifyContent: 'center',
  },
  tabNamed: { flexGrow: 1, flexShrink: 1, flexBasis: 'auto' },
  tabOn: { backgroundColor: '#ffffff26' },
  tabLabel: { flexShrink: 1, color: color.muted, fontFamily: font.medium, fontSize: 13, fontVariant: ['tabular-nums'] },
  tabLabelOn: { color: color.fg, fontFamily: font.semibold },
  member: { gap: 10 },
  memberHead: { minHeight: 44, flexDirection: 'row', alignItems: 'center' },
  memberName: { flex: 1, color: color.fg, fontFamily: font.semibold, fontSize: 15 },
  memberStop: { width: 44, height: 44, marginRight: -10, alignItems: 'center', justifyContent: 'center' },
  state: { minHeight: 24, flexDirection: 'row', alignItems: 'center', gap: 8 },
  fold: { minHeight: 44, flexDirection: 'row', alignItems: 'center', gap: 8 },
  foldLabel: { flex: 1, color: color.fg, fontFamily: font.regular, fontSize: 14 },
  done: { paddingLeft: 22 },
  looks: { flexDirection: 'row', alignItems: 'center', gap: 12 },
  stills: { flex: 1, flexDirection: 'row', flexWrap: 'wrap', gap: 6 },
  still: { borderRadius: 4, overflow: 'hidden', backgroundColor: color.raised },
});
