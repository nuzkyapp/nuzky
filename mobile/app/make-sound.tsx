import { useLocalSearchParams, useRouter } from 'expo-router';
import { useEffect, useState } from 'react';
import { ActivityIndicator, StyleSheet, Text, TextInput, View } from 'react-native';

import type { SoundKind } from '../../src/lib/types';
import { askConsent, loadStatus, useAi } from '../src/ai';
import { call, fail } from '../src/engine';
import { loadElevenLabs, useElevenLabs } from '../src/elevenlabs';
import { MAKER_NAMES, describe, makeSound, price, useMaking, type PhoneMaker, type Prices } from '../src/makeSound';
import { useOnline, useSettings } from '../src/settings';
import { color, field, font } from '../src/theme';
import { Button, FitSheet, Segmented } from '../src/ui';

/** The most the engine takes. */
const MAX_CHARS = 1000;
const USUAL: Record<SoundKind, number> = { effect: 5, music: 30 };
const EXAMPLE: Record<SoundKind, string> = {
  effect: 'An old wooden door creaks open slowly, close by',
  music: 'Calm lo-fi beat with soft piano and warm bass, slow',
};

const lengthLabel = (seconds: number) => (seconds < 60 ? `${seconds} s` : `${seconds / 60} min`);

/** Describes a sound for AI to make on the user's account at OpenRouter or ElevenLabs: how long, what it costs and who gets the words. */
export default function MakeSound() {
  const router = useRouter();
  const { kind } = useLocalSearchParams<{ kind: SoundKind }>();
  const { online } = useOnline();
  const keys = useAi((s) => s.keys);
  const text = useMaking((s) => s.drafts[kind]);
  const making = useMaking((s) => s.making);
  const failure = useMaking((s) => (s.failed?.kind === kind ? s.failed : null));
  const [prices, setPrices] = useState<Prices | null>(null);
  const [seconds, setSeconds] = useState(USUAL[kind]);
  const labs = useElevenLabs((s) => s.account);
  const last = useSettings((s) => s.soundMaker);
  const [picked, setPicked] = useState<PhoneMaker | null>(null);
  const music = kind === 'music';

  useEffect(() => {
    loadStatus().catch(fail);
    loadElevenLabs();
    call<Prices>('soundPrices').then(setPrices).catch(fail);
  }, []);

  const title = music ? 'Make music' : 'Make a sound effect';
  if (!prices || !keys || labs === undefined)
    return (
      <FitSheet title={title}>
        <ActivityIndicator accessibilityLabel="Loading" color={color.muted} style={styles.loading} />
      </FitSheet>
    );

  const ready = { openrouter: keys.openrouter.key, elevenlabs: !!labs };
  const maker = picked ?? last ?? (labs && !ready.openrouter ? 'elevenlabs' : 'openrouter');
  const name = MAKER_NAMES[maker];
  const { company, lengths } = prices[kind][maker];
  const cost = (at: number) => price(lengths.find((length) => length.seconds === at)?.dollars ?? 0);
  const failed = failure?.maker === maker ? failure : null;

  const openKey = async () => {
    if (maker === 'elevenlabs') router.push('/elevenlabs');
    else if (await askConsent('openrouter', 'sounds')) router.push({ pathname: '/ai-key', params: { provider: 'openrouter', use: 'sounds' } });
  };

  const reason = making
    ? 'Another sound is being made. Wait for it or stop it first.'
    : !online
      ? 'Connect to the internet to make a sound.'
      : !text.trim()
        ? `Describe the ${music ? 'music' : 'sound'} first.`
        : null;
  const make = async () => {
    if ((maker === 'openrouter' && !(await askConsent('openrouter', 'sounds'))) || useMaking.getState().making) return;
    router.back();
    makeSound(kind, seconds, maker).catch(fail);
  };
  return (
    <FitSheet title={title}>
      <View style={styles.content}>
        <TextInput
          value={text}
          onChangeText={(next) => describe(kind, next)}
          multiline
          returnKeyType="done"
          submitBehavior="blurAndSubmit"
          maxLength={MAX_CHARS}
          placeholder={EXAMPLE[kind]}
          placeholderTextColor={color.muted}
          accessibilityLabel={music ? 'What music to make' : 'What sound to make'}
          keyboardAppearance="dark"
          selectionColor={color.accent}
          style={styles.input}
        />
        <Segmented
          label="Made by"
          fill
          value={maker}
          options={(['openrouter', 'elevenlabs'] as const).map((value) => ({ value, label: MAKER_NAMES[value] }))}
          onChange={setPicked}
        />
        {!ready[maker] ? (
          <>
            <Text style={styles.text}>
              {maker === 'openrouter' ? 'OpenRouter is a paid service that runs AI.' : 'ElevenLabs is a paid service that makes sounds and voices.'} You need an
              account with credit there and its API key. {lengthLabel(USUAL[kind])} of {music ? 'music' : 'sound'} costs about {cost(USUAL[kind])}.
            </Text>
            <Text style={styles.note}>A ChatGPT plan or an Anthropic key can&apos;t make sounds on the phone.</Text>
            <Button label={maker === 'openrouter' ? 'Add OpenRouter key' : 'Connect ElevenLabs'} onPress={openKey} />
          </>
        ) : (
          <>
            <Segmented
              label="Length"
              fill
              value={seconds}
              options={lengths.map((length) => ({ value: length.seconds, label: lengthLabel(length.seconds) }))}
              onChange={setSeconds}
            />
            <Text style={styles.price}>
              Uses about {cost(seconds)} of your {name} credit. Stopping it can cost the same.
            </Text>
            {failed && (
              <Text accessibilityRole="alert" style={styles.failed}>
                {failed.why}
              </Text>
            )}
            {failed?.badKey ? (
              <Button label={`Replace ${name} key`} onPress={openKey} />
            ) : (
              <Button label="Make" reason={reason} onPress={make} />
            )}
            <Text style={styles.note}>
              {music ? 'No singing and no imitating of real artists.' : 'The length can differ a little.'}{' '}
              {maker === 'openrouter' ? `OpenRouter and ${company}, whose AI makes it, get` : 'ElevenLabs gets'} only this description.
            </Text>
          </>
        )}
      </View>
    </FitSheet>
  );
}

const styles = StyleSheet.create({
  content: { paddingHorizontal: 20, gap: 12 },
  loading: { marginVertical: 32 },
  text: { color: color.fg, fontFamily: font.regular, fontSize: 15, lineHeight: 21 },
  note: { color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
  failed: { color: color.danger, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
  price: { color: color.fg, fontFamily: font.medium, fontSize: 13, lineHeight: 18 },
  input: {
    ...field.box,
    minHeight: 108,
    maxHeight: 180,
    padding: 16,
    paddingTop: 16,
    color: color.fg,
    fontFamily: font.regular,
    fontSize: 15,
    lineHeight: 21,
    textAlignVertical: 'top',
  },
});
