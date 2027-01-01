/** What the backend's error codes mean in words both apps share. It imports nothing, as the phone app bundles it too. */
export type ErrorWords = Record<string, string | ((detail: string) => string)>;

export const sentence = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);

/** Codes whose text already says it all. */
export const asItIs = (...codes: string[]): ErrorWords => Object.fromEntries(codes.map((code) => [code, (detail: string) => detail]));

/** An app's own words for a code come after these. */
export const SHARED_WORDS: ErrorWords = {
  ...asItIs("AGENT_BUSY", "SPLIT_UNAVAILABLE", "HDR_UNAVAILABLE", "FORMAT_UNAVAILABLE", "LANGUAGE_NOT_DRAWN", "MODEL_IN_USE", "NETWORK_MEDIA", "NEWER_FORMAT", "NEWER_PROJECT", "RATE_LIMITED", "SOURCE_REFUSED", "STORAGE_BUSY", "UNREADABLE"),
  ...asItIs(
    "ANSWER_LOST", "ELEVENLABS_KEY", "ELEVENLABS_NOT_AGREED", "ELEVENLABS_NOT_CONNECTED", "ELEVENLABS_REFUSED", "KEY_NOT_ALLOWED", "OUT_OF_CREDITS", "PLAN_NEEDED",
    "NOTHING_TO_DUB", "SAME_LANGUAGE", "DUB_FAILED", "DUB_GONE", "DUB_OUTDATED",
  ),
  ...asItIs(
    "ACCOUNT_CHANGED", "ADMIN_ONLY", "ALREADY_MEMBER", "FILES_UNAVAILABLE", "FILE_CHANGED", "FILE_GONE", "FILE_NOT_SENT", "INVALID_EMAIL", "ITEM_GONE", "LAST_ADMIN", "MAIL_FAILED",
    "NOT_IN_TEAM", "RIGHTS_UNCONFIRMED", "SONG_ON_COMPUTER", "STORAGE_FULL", "TEAM_BLOCKED", "UNKNOWN_TEMPLATE", "TEAM_BUSY", "TEAM_CHANGE_WAITING", "TEAM_FILE_DAMAGED", "TEAM_FILE_MISSING", "TEAM_FILE_REFUSED",
    "TEAM_GONE", "TEAM_INVALID", "TEAM_ITEM_EXISTS", "TEAM_REFUSED", "TEAM_TOO_LARGE", "TEAM_UNWRITABLE", "TOO_MANY_INVITES", "TOO_MANY_ITEMS", "TOO_MANY_TEAMS",
    "SONG_DOES_NOT_FIT", "SONG_NOT_MISSING", "SOUND_ORIGIN", "TEMPLATE_HAS_VIDEO",
  ),
  TEAM_OFFLINE: "Nuzky can't reach your account. Check your internet connection.",
  RECOVERY_PENDING: "Choose what happens to the unfinished AI edit first.",
  RUN_ACTIVE: "AI is editing. Stop it to edit yourself.",
  EDITED_ELSEWHERE: (detail) => `${detail.replace(/ edits this project now$/, "")} edits this project now. Choose Edit here to go on with it on this device.`,
  RUN_BUSY: "An AI edit is still open. Stop it first.",
  EPOCH_CHANGED: "Another project was opened meanwhile, so this did not happen.",
  NEWER_NUZKY: "A newer Nuzky saved that version. Update Nuzky to see or restore it.",
  EDIT_REJECTED: (detail) => {
    const what = detail.replace(/; project unchanged$/, "").replace(/\.$/, "");
    // A clip, track or media item that went away meanwhile, e.g. through Undo or an AI edit.
    const gone = /^unknown (clip|track|asset|media)\b/i.exec(what);
    if (gone) return `That ${gone[1] === "asset" ? "media item" : gone[1].toLowerCase()} was removed meanwhile, so nothing changed.`;
    return `${sentence(what)}. The project is unchanged.`;
  },
  INVALID_PROJECT: (detail) => `That change would break the project (${detail}), so it was not made.`,
  AUDIO_NOT_READY: "The sound of the clips is still being prepared. Try again in a moment.",
  DESTINATION_EXISTS: "A file with that name already exists.",
  HISTORY_CORRUPT: "That version could not be read, so the project is unchanged.",
  // The models' ids are for agents.
  MODEL_WEAK: (detail) => detail.replace(/ \([\w.-]+\)/g, ""),
  MODEL_NO_MEMORY: (detail) => detail,
  MODEL_INVALID: "The model did not download completely. Try again to download it anew.",
  NO_ROOM: (detail) => sentence(detail),
  THUMBNAIL_MISSING: "This project has no cover in that format yet.",
  NOT_SUGGESTED: "That suggestion is gone; the style was learned again meanwhile.",
  NOTHING_TO_REVERT: "That rule has not changed, so there is nothing to put back.",
  UNKNOWN_RULE: "That rule is no longer in your style.",
  // The sound library's errors already say what happened; a technical reason in brackets is dropped.
  OFFLINE: (detail) => detail.replace(/ \(.*\)$/, ""),
  SOURCE_FAILED: (detail) => detail.replace(/ \(.*\)$/, ""),
  SOUND_UNAVAILABLE: (detail) => detail.replace(/ \(.*\)$/, ""),
  INVALID_KEY: "A Freesound API key has only letters and digits. Copy it again from Freesound.",
  NAME_INVALID: (detail) => sentence(detail) + ".",
  NAME_EXISTS: (detail) => sentence(detail) + ".",
  NAMES_FULL: (detail) => sentence(detail) + ".",
  TOO_LONG: (detail) => sentence(detail) + ".",
  SIGN_IN_FAILED: (detail) => sentence(detail.replace(/\.$/, "")) + ".",
};
