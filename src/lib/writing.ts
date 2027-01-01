/** How languages write words and sentences, as crates/engine/src/writing.rs. The phone app shares it, so it imports nothing of Tauri, the store or the DOM. */

/** Chinese and Japanese, which put no spaces between words, nor beside a foreign one. */
const CJK = /[\u2e80-\u312f\u31a0-\u4dbf\u4e00-\u9fff\uf900-\ufaff\uff01-\uff9f\u{20000}-\u{3ffff}]/u;

/** Whether a space stands between two words said after each other. */
export function spaced(before: string, after: string) {
  const last = [...before.slice(-2)].at(-1);
  const first = [...after.slice(0, 2)][0];
  if (!last || !first) return false;
  return !CJK.test(last) && !CJK.test(first);
}

/** Words as they are written after each other, with spaces only where their writing has them. */
export const joinWords = (words: string[]) => words.reduce((text, word) => `${text}${spaced(text, word) ? " " : ""}${word}`, "");

/** A word that ends a sentence, perhaps inside quotes or brackets. */
export const endsSentence = (word: string) => /[.!?…。！？．｡؟۔।॥։።។။]["'”“’»«)\]」』）］】》〉]*\s*$/.test(word);
