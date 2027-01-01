import { CameraView, useCameraPermissions } from 'expo-camera';
import { useRouter } from 'expo-router';
import { X } from 'lucide-react-native';
import { useEffect, useRef, useState } from 'react';
import { ActivityIndicator, Linking, StyleSheet, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { useSides } from '../src/layout';
import { EdgeButtons } from '../src/Screen';
import { LARGE_TEXT, color, font } from '../src/theme';
import { Button, GlassButton } from '../src/ui';

const isCode = (text: string) => /\/link#[\w-]{43}$/.test(text) || /^nuzky:\/\/link\?secret=[\w-]{43}$/.test(text);

/** The camera, open only here, that reads the code Nuzky shows on a computer. */
export default function Scan() {
  const router = useRouter();
  const insets = useSafeAreaInsets();
  const sides = useSides();
  const [permission, ask] = useCameraPermissions();
  const [other, setOther] = useState(false);
  const read = useRef(false);
  const undecided = permission && !permission.granted && permission.canAskAgain;
  useEffect(() => {
    if (undecided) ask();
  }, [undecided, ask]);

  const found = (text: string) => {
    if (read.current) return;
    if (!isCode(text)) return setOther(true);
    read.current = true;
    router.replace({ pathname: '/link', params: { code: text } });
  };

  return (
    <View style={styles.screen}>
      {permission?.granted ? (
        <CameraView style={StyleSheet.absoluteFill} facing="back" barcodeScannerSettings={{ barcodeTypes: ['qr'] }} onBarcodeScanned={({ data }) => found(data)} />
      ) : (
        !permission && <ActivityIndicator color={color.muted} style={styles.waiting} />
      )}
      {permission?.granted && <View pointerEvents="none" style={[styles.frame, { marginLeft: sides.left, marginRight: sides.right }]} />}
      <EdgeButtons>
        <GlassButton Icon={X} label="Close" onPress={() => router.back()} style={[styles.close, { top: insets.top + 8 }]} />
      </EdgeButtons>
      <View style={[styles.words, { paddingLeft: 24 + sides.left, paddingRight: 24 + sides.right, paddingBottom: insets.bottom + 28 }]}>
        <Text accessibilityRole="header" maxFontSizeMultiplier={LARGE_TEXT} style={styles.title}>
          {permission && !permission.granted ? 'Nuzky needs the camera to read the code' : 'Scan the code on your computer'}
        </Text>
        <Text accessibilityLiveRegion="polite" style={styles.text}>
          {permission && !permission.granted
            ? 'Allow it in the phone’s settings, or go back and sign in another way.'
            : other
              ? 'That is another code. In Nuzky on your computer, press the code button at the top of the window.'
              : 'In Nuzky on your computer, press the code button at the top of the window.'}
        </Text>
        {permission && !permission.granted && !permission.canAskAgain && <Button label="Open Settings" onPress={() => Linking.openSettings()} />}
      </View>
    </View>
  );
}

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: '#000', justifyContent: 'flex-end' },
  waiting: { ...StyleSheet.absoluteFill },
  close: { position: 'absolute', left: 16 },
  frame: { position: 'absolute', alignSelf: 'center', top: '24%', width: 250, height: 250, borderRadius: 32, borderWidth: 3, borderColor: '#ffffffd9' },
  words: { gap: 8, paddingTop: 48, backgroundImage: 'linear-gradient(180deg, #00000000 0%, #000000c0 40%)' },
  title: { color: color.fg, fontFamily: font.bold, fontSize: 24, letterSpacing: -0.4 },
  text: { color: '#d5d5da', fontFamily: font.regular, fontSize: 16, lineHeight: 22, marginBottom: 8 },
});
