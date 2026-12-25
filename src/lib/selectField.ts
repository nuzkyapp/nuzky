/**
 * Selects a field's text and keeps it selected until the user types, clicks in the field or leaves it. WebKitGTK 2.54
 * moves the caret to the end a moment after a field that has just appeared takes the focus, so typing appended; only a
 * `selectionchange` tells of it, which React's onSelect missed. Returns what ends the keeping.
 */
export function selectUntilTouched(field: HTMLInputElement | HTMLTextAreaElement): () => void {
  const keep = () => {
    if (!field.isConnected) stop();
    else if (document.activeElement === field && (field.selectionStart !== 0 || field.selectionEnd !== field.value.length)) field.select();
  };
  const touches = ["pointerdown", "keydown", "input", "blur"] as const;
  const stop = () => {
    document.removeEventListener("selectionchange", keep, true);
    for (const touch of touches) field.removeEventListener(touch, stop);
  };
  document.addEventListener("selectionchange", keep, true);
  for (const touch of touches) field.addEventListener(touch, stop);
  field.select();
  return stop;
}
