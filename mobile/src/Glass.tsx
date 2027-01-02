import { Host, RNHostView, ZStack } from '@expo/ui/swift-ui';
import { glassEffect } from '@expo/ui/swift-ui/modifiers';
import type { ReactNode } from 'react';
import { StyleSheet, View, type StyleProp, type ViewStyle } from 'react-native';

import { color, liquidGlass } from './theme';

export const glassShadow = '0px 8px 24px #00000066';
export const glassTint = '#26262a99';

type Props = {
  radius: number;
  tint?: string;
  solid?: string;
  fill?: boolean;
  shadow?: string | false;
  style?: StyleProp<ViewStyle>;
  children: ReactNode;
};

/** A glass surface. SwiftUI would push what is in it out of the window's safe areas, where the controls of some windows stand. */
export function Glass({ radius, tint, solid = color.panel, fill, shadow = glassShadow, style, children }: Props) {
  const shape: ViewStyle = { borderRadius: radius, boxShadow: shadow || undefined };
  const rim = <View pointerEvents="none" style={[styles.rim, { borderRadius: radius }, corners(style)]} />;
  if (!liquidGlass) {
    return (
      <View style={[shape, { backgroundColor: tint ?? solid }, style]}>
        {children}
        {rim}
      </View>
    );
  }
  return (
    <Host matchContents={fill ? { vertical: true } : true} ignoreSafeArea="container" style={[shape, style]}>
      <ZStack
        modifiers={[
          glassEffect({ glass: { variant: 'clear', interactive: true, tint: tint ?? glassTint }, shape: 'roundedRectangle', cornerRadius: radius }),
        ]}>
        <RNHostView matchContents={fill ? { vertical: true } : true}>
          <View>
            {children}
            {rim}
          </View>
        </RNHostView>
      </ZStack>
    </Host>
  );
}

const CORNERS = ['borderTopLeftRadius', 'borderTopRightRadius', 'borderBottomLeftRadius', 'borderBottomRightRadius'] as const;

function corners(style: StyleProp<ViewStyle>): ViewStyle {
  const flat = StyleSheet.flatten(style) ?? {};
  return Object.fromEntries(CORNERS.filter((key) => flat[key] !== undefined).map((key) => [key, flat[key]]));
}

const styles = StyleSheet.create({
  rim: { ...StyleSheet.absoluteFill, borderWidth: 1, borderColor: color.rim },
});
