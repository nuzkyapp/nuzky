import { SHARED_WORDS, sentence, type ErrorWords } from '../../src/lib/errorWords';

/** What the engine's error codes mean for someone editing on a phone, with what to do next. A function gets the text after the code. */
const PLAIN: ErrorWords = {
  ...SHARED_WORDS,
  APP_CLOSED: 'The project was closed, so this stopped.',
  BACKUP_FAILED: 'Nuzky could not keep a copy of this older project before changing it. Free up space on the phone, then try again.',
  CACHE_UNAVAILABLE: 'Nuzky could not save what it prepared. Free up space on the phone, then try again.',
  CANCELLED: 'Stopped.',
  CLIP_NOT_FOUND: 'That clip was removed meanwhile, so nothing changed.',
  CODE_ENDED: 'The code was used already or is too old. The computer shows a new one every few minutes.',
  CRASHED: 'Nuzky hit a bug and stopped. Try again, and if it happens again, report it in Settings, Report a bug.',
  CUT_LEVEL_UNWRITABLE: 'How tight cuts are could not be saved. Free up space on the phone, then try again.',
  DOWNLOAD_FAILED: 'The download stopped. Check your connection, then try again.',
  DOWNLOAD_STALLED: 'The download stopped. Check your connection, then try again.',
  INVALID_RANGE: (detail) =>
    detail.startsWith("the thumbnail's frame") ? "The cover's frame was cut out of the video. Choose another one." : `${sentence(detail)}.`,
  JOB_FAILED: 'It stopped unexpectedly. Try again.',
  KEYCHAIN_UNAVAILABLE: "Nuzky could not use the phone's secure storage. Unlock the phone, then try again.",
  MEDIA_MISSING: (detail) => `${detail.split('/').pop()} is missing. Find it again, then try again.`,
  INVALID_ARGUMENTS: (detail) => `${sentence(detail)}.`,
  MODEL_MISSING: (detail) =>
    detail.startsWith('Download') ? detail : 'This needs a model that is not on the phone yet. Download it in Settings.',
  MP3_UNAVAILABLE: 'This Nuzky cannot write MP3. Export as M4A instead.',
  NAME_TAKEN: (detail) => `${sentence(detail)}.`,
  NAMES_UNREADABLE: 'Your saved names could not be read. Transcription goes on without them.',
  NAMES_UNWRITABLE: 'Your names could not be saved. Free up space on the phone, then try again.',
  NOTHING_KEPT: 'Turn on at least one thing.',
  NOTHING_TO_EXPORT: (detail) => `${sentence(detail)}.`,
  NOTHING_TO_UNDO: 'A later restore replaced this one. Restore from History instead.',
  NOT_KEPT: 'That version is no longer kept.',
  NOT_MEASURED: 'Nuzky no longer has what it measured. Measure the video again.',
  NOT_WRITABLE: 'Nuzky could not save the file there.',
  NO_CODE: 'That is no code of Nuzky\'s. In Nuzky on your computer, press the code button at the top of the window.',
  NO_MATCH: (detail) => `${sentence(detail)}.`,
  NO_PICTURE: (detail) => `${detail}.`,
  NO_SPACE: (detail) => spaceText(detail) ?? 'The phone is out of space. Free some up, then try again.',
  NO_WORDS: 'Transcribe the video first, then try again.',
  OUTPUT_EXISTS: 'A file with that name appeared while exporting. Export again.',
  RESTORE_CHANGED: 'It changed meanwhile. Check what restoring does now, then restore again.',
  RUN_UNAVAILABLE: 'The project as it was before or after this AI edit is no longer kept.',
  SETTINGS_UNREADABLE: (detail) => `${sentence(detail.split(':')[0])}. Restart Nuzky, then try again.`,
  SETTINGS_UNWRITABLE: 'Nuzky could not save the setting. Free up space on the phone, then try again.',
  SIGNED_OUT: 'Sign in to your Nuzky account in Settings first.',
  SIGN_IN_FAILED: "Signing in didn't work. Check your connection, then try again.",
  SIGN_IN_DENIED: 'Signing in was cancelled.',
  SIGN_IN_TIMEOUT: 'Nuzky stopped waiting for the sign-in. Try again.',
  SPEECH_CHANGED: 'What is said on the timeline changed meanwhile. Try again.',
  STORE_UNREADABLE: (detail) =>
    /caption styles/.test(detail)
      ? 'Your caption styles could not be read. Restart Nuzky, then try again.'
      : 'The saved transcripts could not be read. Transcribe the video again.',
  STORE_WRITE_FAILED: 'Nuzky could not save it. Free up space on the phone, then try again.',
  STYLE_CHANGED: 'Your style changed meanwhile. Open it again and redo your change.',
  SYNC_FAILED: "Nuzky couldn't reach your account. Check your connection, then try again.",
  TEMPLATE_EXISTS: (detail) => `${sentence(detail)}.`,
  TOO_MANY: 'Too many tries. Wait a minute, then try again.',
  TRANSCRIPT_MISSING: 'Transcribe the video first, then try again.',
  UNKNOWN_CLIP: 'That clip was removed meanwhile. Close this and try again.',
  UNKNOWN_TEMPLATE: 'That template was deleted meanwhile.',
  UNKNOWN_STYLE: 'That style was deleted meanwhile.',
  UNKNOWN_VERSION: 'That version is no longer kept.',
  VISION_UNAVAILABLE: "Faces and people can't be found on this phone.",
};

/** Bytes as people read them, in the GB phones count in. */
export const amount = (bytes: number) => (bytes >= 1e9 ? `${(bytes / 1e9).toFixed(1)}\u00a0GB` : `${Math.ceil(bytes / 1e6)}\u00a0MB`);

/** What a `NO_SPACE: <needed> <free>` of the engine says, in bytes. */
export function spaceText(detail: string) {
  const [need, free] = (detail.match(/\d{4,}/g) ?? []).map(Number);
  if (!need || free === undefined) return null;
  return `This needs ${amount(need)}, and the phone has ${amount(free)} free. Free up ${amount(need - free)}, then try again.`;
}

/** What starts anew when the engine keeps a damaged settings file aside, by what it calls the settings. */
const ANEW: Record<string, string> = {
  'How tight transcript cuts are':
    'The setting for how tight cuts are was damaged and is back at its default. Choose it again in Transcript.',
  'Your saved names': 'Your saved names were damaged, so their list starts empty. Add them again in Settings, Captions model.',
  'Your caption styles': 'Your caption styles were damaged, so their list starts empty.',
  'Your privacy choices': 'Your choices of what to share with Nuzky were damaged, so nothing is shared. Choose again in Settings.',
  'Your list of LUTs': 'The list of your LUTs was damaged, so it starts empty. Import them again.',
  'Your sound library settings': 'The settings of the sound library were damaged and are back at their defaults.',
};

/** The engine's word about settings it kept aside, without the file's name. */
export function startedAnew(said: string) {
  const what = said.split(' could not be read.')[0];
  return ANEW[what] ?? `${what} could not be read and started anew.`;
}
/** Why a file already named could not be opened, with the whole path the phone keeps it under. */
const PATH_AGAIN = /: Cannot open \/[\s\S]*$/;

const FULL_DISK = /os error 28\b|No space left on device|ENOSPC/;

/** Whether the phone has too little space for it, asked of the error itself. */
export const outOfSpace = (error: string) => /NO_SPACE: /.test(error) || FULL_DISK.test(error);

/**
 * An error in plain words: a known code becomes what it means, wherever it sits in the text, and one Nuzky has no words
 * for loses its code. Compare codes with the error itself, never with this.
 */
export function plain(text: string): string {
  // The native module wraps an error in what was called: "Calling … has failed\n→ Caused by: …".
  const cause = text.split('Caused by: ').at(-1)!;
  const bare = cause.replace(/^(?:[\w$]+\.)+\w*(?:Exception|Error): /, '');
  if (FULL_DISK.test(bare)) return 'The phone is out of space. Free some up, then try again.';
  const known = bare.replace(/\b([A-Z][A-Z_]{3,}): ?([\s\S]*)$/, (all, code: string, detail: string) => {
    const words = PLAIN[code];
    return words === undefined ? all : typeof words === 'string' ? words : words(detail);
  });
  return known.replace(/^[A-Z_]{4,}: /, '').replace(PATH_AGAIN, '.');
}
