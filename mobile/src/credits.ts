import { Alert } from 'react-native';

import { copyText } from '../modules/nuzky-engine';
import { message, useEngine } from './engine';
import { say } from './Messages';

/** Puts the credits CC BY sounds and footage ask for on the clipboard, for the video's description. */
export const copyCredits = (text: string) =>
  copyText(text).then(
    () => say("Credits copied. Paste them into the video's description."),
    (e) => useEngine.setState({ error: message(e) }),
  );

/** Says that exported videos need credit, and offers the text. */
export const offerCredits = (texts: string[]) =>
  Alert.alert(
    texts.length === 1 ? 'A reel needs credits' : `${texts.length} reels need credits`,
    `${texts.length === 1 ? 'It uses' : 'They use'} sounds or footage whose licence asks for the author in the description.`,
    [
      { text: 'Not now', style: 'cancel' },
      { text: 'Copy credits', isPreferred: true, onPress: () => copyCredits([...new Set(texts)].join('\n\n')) },
    ],
  );
