import { useRouter } from 'expo-router';
import { useEffect, useState } from 'react';
import { Alert } from 'react-native';

import { WAIT, aiReady, askConsent, editWith, loadModels, loadStatus, planReady, signIn, useAi, type KeyProvider } from './ai';
import { message } from './engine';
import { say } from './Messages';
import { useOnline } from './settings';

export const KEY_OPTIONS: { provider: KeyProvider; title: string; company: string }[] = [
  { provider: 'claude', title: 'Claude', company: 'Anthropic' },
  { provider: 'openrouter', title: 'OpenRouter', company: 'OpenRouter' },
];

/** Choosing who edits: each AI asks for consent, then for its key or sign-in when it has none. */
export function useAiChoice() {
  const router = useRouter();
  const status = useAi((s) => s.status);
  const keys = useAi((s) => s.keys);
  const working = useAi((s) => !!s.turn);
  const hasModels = useAi((s) => s.models !== null);
  const { online } = useOnline();
  const [signingIn, setSigningIn] = useState(false);
  const chatGptReady = planReady(status);
  const ready = aiReady({ status, keys });

  useEffect(() => {
    loadStatus().catch(() => {});
  }, []);
  useEffect(() => {
    if (ready && online && !hasModels) loadModels();
  }, [ready, online, hasModels]);

  const openKey = (provider: KeyProvider) => router.push({ pathname: '/ai-key', params: { provider } });

  const pickKey = async (provider: KeyProvider) => {
    if (working) return say(WAIT);
    if (!(await askConsent(provider))) return;
    if (keys?.[provider].key) editWith(provider);
    else openKey(provider);
  };

  const startSignIn = async (anotherAccount: boolean) => {
    setSigningIn(true);
    const why = await signIn(anotherAccount).catch((e) => message(e));
    setSigningIn(false);
    if (why) Alert.alert("Signing in didn't work", why);
  };

  const pickChatGpt = async () => {
    if (working) return say(WAIT);
    if (!(await askConsent('chatgpt'))) return;
    if (chatGptReady) editWith('chatgpt');
    else await startSignIn(status?.state === 'signedIn');
  };

  const chatGptDetail =
    status?.state === 'signedIn'
      ? status.plan
        ? `Your ChatGPT plan${status.email ? ` · ${status.email}` : ''}`
        : "ChatGPT hasn't allowed Nuzky to use your plan. Tap to sign in again."
      : status?.notice === 'notRevoked'
        ? "Signed out here, but Nuzky couldn't reach ChatGPT to end the sign-in there."
        : status?.notice === 'ended'
          ? 'Your sign-in ended. Sign in again.'
          : online
            ? 'Your ChatGPT plan'
            : 'Sign in when you are online';

  return { chatGptDetail, chatGptReady, openKey, pickChatGpt, pickKey, signingIn, startSignIn };
}
