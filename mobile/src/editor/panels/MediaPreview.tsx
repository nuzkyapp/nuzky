import { useEvent } from 'expo';
import { Image } from 'expo-image';
import { useVideoPlayer, VideoView } from 'expo-video';
import { Pause, Play } from 'lucide-react-native';
import { useEffect, useState } from 'react';
import { StyleSheet, Text, View } from 'react-native';

import { GlassButton } from '../../ui';
import { color, font, timecode } from '../../theme';
import type { Asset } from './Media';
import { Slider } from './Slider';

/** A video, picture or sound of the project's media, played from its file before it goes on the timeline. */
export function MediaPreview({ asset }: { asset: Asset }) {
  const uri = encodeURI(`file://${asset.path}`);
  if (asset.kind === 'image') return <Image source={{ uri }} contentFit="contain" style={styles.stage} accessibilityLabel={asset.name} />;
  return <Player key={asset.path} asset={asset} uri={uri} />;
}

function Player({ asset, uri }: { asset: Asset; uri: string }) {
  const player = useVideoPlayer(uri, (p) => {
    p.timeUpdateEventInterval = 0.1;
    p.play();
  });
  const { currentTime } = useEvent(player, 'timeUpdate', {
    currentTime: 0,
    currentLiveTimestamp: null,
    currentOffsetFromLive: null,
    bufferedPosition: 0,
  });
  const { isPlaying } = useEvent(player, 'playingChange', { isPlaying: false });
  const { status } = useEvent(player, 'statusChange', { status: player.status });
  const [drag, setDrag] = useState<number | null>(null);
  const seconds = Math.max(0.1, asset.durationUs / 1e6);
  const at = drag ?? currentTime;
  const ended = !isPlaying && currentTime >= seconds - 0.2;
  useEffect(() => {
    if (drag !== null) player.currentTime = drag;
  }, [drag, player]);
  if (status === 'error')
    return (
      <View style={[styles.stage, styles.center]}>
        <Text style={styles.note}>The phone cannot play this file here. Nuzky plays it on the timeline.</Text>
      </View>
    );
  return (
    <>
      <View style={styles.stage}>
        <VideoView player={player} nativeControls={false} contentFit="contain" style={StyleSheet.absoluteFill} />
      </View>
      <View style={styles.controls}>
        <GlassButton
          Icon={isPlaying ? Pause : Play}
          label={isPlaying ? 'Pause' : 'Play'}
          onPress={() => (isPlaying ? player.pause() : ended ? player.replay() : player.play())}
        />
        <View style={styles.slider}>
          <Slider
            label="Position"
            text={timecode(at * 1e6, false)}
            value={at / seconds}
            onChange={(share) => {
              player.pause();
              setDrag(share * seconds);
            }}
            onDone={(share) => {
              player.currentTime = share * seconds;
              setDrag(null);
            }}
          />
        </View>
        <Text style={styles.time}>{`${timecode(at * 1e6, false)} / ${timecode(asset.durationUs, false)}`}</Text>
      </View>
    </>
  );
}

const styles = StyleSheet.create({
  stage: { flex: 1, borderRadius: 12, overflow: 'hidden', backgroundColor: color.stage },
  center: { alignItems: 'center', justifyContent: 'center', padding: 24 },
  note: { color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18, textAlign: 'center' },
  controls: { flexDirection: 'row', alignItems: 'center', gap: 12 },
  slider: { flex: 1 },
  time: { color: color.muted, fontFamily: font.mono, fontSize: 12 },
});
