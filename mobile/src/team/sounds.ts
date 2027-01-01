import type { Credit, SoundKind, TeamEntry } from '../../../src/lib/types';
import type { SoundItem } from '../components/SoundRow';
import { ON_COMPUTER, standing, unusable } from './words';

const PREFIX = 'team:';
export const isShared = (row: SoundItem) => row.id.startsWith(PREFIX);
export const sharedId = (row: SoundItem) => row.id.slice(PREFIX.length);

/** The music or the effects of a team as rows of the sound library. A song from YouTube is there, greyed out with the reason. */
export const sharedSounds = (items: TeamEntry[], kind: SoundKind): SoundItem[] =>
  items
    .filter(({ item }) => (item.kind === 'youtube-song' ? kind === 'music' : item.kind === 'sound' && (item.meta.role ?? 'music') === kind))
    .map((entry) => {
      const { item } = entry;
      const { credit, durationUs = 0 } = item.meta as { credit?: Credit; durationUs?: number };
      const youtube = item.kind === 'youtube-song';
      const plain = !entry.refused && !entry.waiting && entry.file === 'here';
      return {
        id: `${PREFIX}${item.id}`,
        title: item.name,
        author: credit?.author ?? '',
        durationUs,
        license: credit?.license ?? null,
        youtube,
        off: youtube ? `${item.name} is from YouTube. Add it in Nuzky on your computer.` : unusable(entry),
        byline: youtube ? ON_COMPUTER : credit && plain ? undefined : standing(entry),
      };
    });
