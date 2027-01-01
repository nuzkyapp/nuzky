import { router } from 'expo-router';
import { create } from 'zustand';

type Choice = {
  title: string;
  value?: string;
  /** Hearing the language in each video is a choice too. */
  auto?: boolean;
  /** Those not offered here. */
  without?: string[];
  onPick: (code: string) => void;
  onClose?: () => void;
};

/** What the list of languages is open for. */
export const useLanguageChoice = create<{ asked: Choice | null }>(() => ({ asked: null }));

/** Opens the searchable list of the offered languages. */
export function askLanguage(asked: Choice) {
  useLanguageChoice.setState({ asked });
  router.push('/languages');
}
