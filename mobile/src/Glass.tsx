import { Host, RNHostView, ZStack } from '@expo/ui/swift-ui';
import { glassEffect } from '@expo/ui/swift-ui/modifiers';
import type { ReactNode } from 'react';
import { View, type StyleProp, type ViewStyle } from 'react-native';

import { color, liquidGlass } from './theme';

type Props = {
  radius: number;
  tint?: string;
  solid?: string;
  /** Takes its width from its own style instead of its content. */
  fill?: boolean;
  style?: StyleProp<ViewStyle>;
  children: ReactNode;
};

/** The system's Liquid Glass on iOS 26 and later; a solid surface elsewhere, as in the Android screens. */
export function Glass({ radius, tint, solid = color.panel, fill, style, children }: Props) {
  if (!liquidGlass) {
    return <View style={[{ backgroundColor: tint ?? solid, borderRadius: radius }, style]}>{children}</View>;
  }
  return (
    <Host matchContents={fill ? { vertical: true } : true} style={style}>
      <ZStack
        modifiers={[
          glassEffect({ glass: { variant: 'regular', interactive: true, tint }, shape: 'roundedRectangle', cornerRadius: radius }),
        ]}>
        <RNHostView matchContents={fill ? { vertical: true } : true}>
          <View>{children}</View>
        </RNHostView>
      </ZStack>
    </Host>
  );
}
