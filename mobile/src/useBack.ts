import { useFocusEffect } from 'expo-router';
import { useCallback, useRef } from 'react';
import { BackHandler } from 'react-native';

/** While the screen is in front, Android's Back runs `back`, which answers whether it did something with it. */
export function useBack(back: () => boolean) {
  const latest = useRef(back);
  latest.current = back;
  useFocusEffect(
    useCallback(() => {
      const sub = BackHandler.addEventListener('hardwareBackPress', () => latest.current());
      return () => sub.remove();
    }, []),
  );
}
