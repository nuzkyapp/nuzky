import { useEffect, useRef, useState } from 'react';
import { AccessibilityInfo, AppState, Keyboard, Platform } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { clock24 } from '../modules/nuzky-engine';

/** The clock the phone's status bar shows, which its settings choose apart from the language. */
export const hourCycle = () => (clock24() ? 'h23' : 'h12');

/** How much of the window's bottom the keyboard covers. React Native tells of it before it moves on iOS only, and on
 * Android leaves out the navigation bar under it. */
export function useKeyboardHeight() {
  const insets = useSafeAreaInsets();
  const [height, setHeight] = useState(0);
  useEffect(() => {
    const ios = Platform.OS === 'ios';
    const shown = Keyboard.addListener(ios ? 'keyboardWillShow' : 'keyboardDidShow', (e) => setHeight(e.endCoordinates.height));
    const hidden = Keyboard.addListener(ios ? 'keyboardWillHide' : 'keyboardDidHide', () => setHeight(0));
    return () => {
      shown.remove();
      hidden.remove();
    };
  }, []);
  return height && Platform.OS === 'android' ? height + insets.bottom : height;
}

/** Whether the system asks for less motion: loops then stand still. */
export function useReducedMotion() {
  const [reduced, setReduced] = useState(false);
  useEffect(() => {
    AccessibilityInfo.isReduceMotionEnabled()
      .then(setReduced)
      .catch(() => {});
    const changed = AccessibilityInfo.addEventListener('reduceMotionChanged', setReduced);
    return () => changed.remove();
  }, []);
  return reduced;
}

/** Reads `text` out once when it appears, for a notice that comes by itself. */
export function useAnnounced(text: string) {
  const said = useRef('');
  useEffect(() => {
    if (said.current === text) return;
    said.current = text;
    AccessibilityInfo.announceForAccessibility(text);
  }, [text]);
}

/** Resolves once Nuzky is on screen, for what the system refuses an app in the background, such as the share sheet. */
export function onScreen() {
  return new Promise<void>((resolve) => {
    if (AppState.currentState === 'active') return resolve();
    const changed = AppState.addEventListener('change', (state) => {
      if (state !== 'active') return;
      changed.remove();
      resolve();
    });
  });
}
