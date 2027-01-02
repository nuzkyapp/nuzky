import { useState } from 'react';
import { Image, StyleSheet, Text, View } from 'react-native';

import type { AccountStatus } from '../../../src/lib/types';
import { color, font } from '../theme';

/** Who is signed in, in a circle: the picture of a Google account, else the first letter. */
export function AccountPicture({ status, size }: { status: Extract<AccountStatus, { state: 'signedIn' }>; size: number }) {
  const [broken, setBroken] = useState<string | null>(null);
  const picture = status.picture !== broken ? status.picture : null;
  return (
    <View
      accessibilityElementsHidden
      importantForAccessibility="no-hide-descendants"
      style={[styles.circle, { width: size, height: size, borderRadius: size / 2 }]}>
      {picture ? (
        <Image source={{ uri: picture }} fadeDuration={0} onError={() => setBroken(picture)} style={{ width: size, height: size }} />
      ) : (
        <Text allowFontScaling={false} style={[styles.initial, { fontSize: size * 0.41 }]}>
          {[...(status.name || status.email).trim()][0]?.toUpperCase()}
        </Text>
      )}
    </View>
  );
}

const styles = StyleSheet.create({
  circle: { backgroundColor: color.raised, alignItems: 'center', justifyContent: 'center', overflow: 'hidden' },
  initial: { color: color.fg, fontFamily: font.semibold },
});
