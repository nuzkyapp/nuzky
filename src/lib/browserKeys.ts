import { MAC } from "./system";

/**
 * The web view's own keys and menu, which would reload the window, print it or open the browser's find bar over the
 * editor. Nuzky's shortcuts on the same keys still work, as only the browser's action is prevented.
 */
const PLAIN = new Set(["F3", "F5", "F7"]);
const WITH_CTRL = new Set(["KeyF", "KeyG", "KeyP", "KeyR"]);

const isBrowserKey = (e: KeyboardEvent) => PLAIN.has(e.key) || ((MAC ? e.metaKey : e.ctrlKey) && !e.altKey && WITH_CTRL.has(e.code));

const hasTextMenu = (target: EventTarget | null) =>
  !!window.getSelection()?.toString() || (target instanceof Element && !!target.closest("input, textarea, [contenteditable]"));

if (import.meta.env.PROD) {
  window.addEventListener("keydown", (e) => {
    if (isBrowserKey(e)) e.preventDefault();
  });
  window.addEventListener("contextmenu", (e) => {
    if (!hasTextMenu(e.target)) e.preventDefault();
  });
}
