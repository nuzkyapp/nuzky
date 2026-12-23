import { create } from "zustand";
import { api, errorText } from "./api";
import type { EffectKind, PluginEffect } from "./effects";
import { galleryError, installGalleryPlugin, loadGallery, openGalleryPlugin, showTab, stopInstall, useGallery, type GalleryPlugin } from "./gallery";
import { usePlugins, type EffectIssue } from "./plugins";
import { currentEpoch, useEditor } from "./store";

export interface SharedLook {
  plugin: GalleryPlugin;
  id: string;
  name: string;
  preview: boolean;
}

/** `browsing`: the user asked to see the gallery in the tabs, which stays so until Nuzky closes; nothing is read before. */
export const useShared = create<{ browsing: boolean; jump: boolean; previews: Record<string, string | null> }>(() => ({ browsing: false, jump: false, previews: {} }));

export function browseShared() {
  useShared.setState({ browsing: true });
  void loadGallery();
}

/** Shows the gallery's part of the open tab, reading the list first when it was not read yet. */
export function jumpToShared() {
  useShared.setState({ jump: true });
  if (!useShared.getState().browsing) browseShared();
}

/** The gallery's looks of one kind that are not on this computer. One whose plugin has a script stays in the Plugins tab, which says what it does. */
export const sharedLooks = (list: GalleryPlugin[], kind: EffectKind): SharedLook[] =>
  list
    .filter((p) => p.onlyLooks && p.state === "available")
    .flatMap((p) => p.looks.filter((l) => l.kind === kind).map((l) => ({ plugin: p, id: l.id, name: l.name, preview: l.preview })));

export const previewKey = (look: SharedLook) => `${look.plugin.key}/${look.id}`;

const AT_ONCE = 4;
let running = 0;
const waiting: SharedLook[] = [];
const asked = new Set<string>();

/** Reads a look's picture once, a few at a time; `null` once it cannot be shown. */
export function loadPreview(look: SharedLook) {
  const key = previewKey(look);
  if (!look.preview || asked.has(key)) return;
  asked.add(key);
  waiting.push(look);
  next();
}

function next() {
  while (running < AT_ONCE && waiting.length > 0) {
    const look = waiting.shift()!;
    running++;
    api
      .galleryPreview(look.plugin.id, look.id)
      .catch((e) => {
        console.error("gallery_preview", errorText(e));
        // Read again with the next list, as after Try again.
        asked.delete(previewKey(look));
        return null;
      })
      .then((url) => {
        useShared.setState((s) => ({ previews: { ...s.previews, [previewKey(look)]: url } }));
        running--;
        next();
      });
  }
}

/** Installs the look's plugin, then hands the installed look over, unless another project was opened meanwhile. */
export async function addShared(look: SharedLook, put: (effect: PluginEffect) => void) {
  const epoch = currentEpoch();
  if (!(await installGalleryPlugin(look.plugin, null, true))) return;
  const effect = usePlugins.getState().list?.find((p) => p.id === look.plugin.id)?.effects.find((e) => e.id === look.id);
  if (effect && !effect.error && currentEpoch() === epoch) put(effect);
}

const listed = (names: string[]) => [...new Set(names)].join(", ");

let looking = false;

/** Looks for effects a project lacks in the gallery and adds those it has, once the user asks for them. */
export async function getMissing(issues: EffectIssue[]) {
  const { toast, dismissToast } = useEditor.getState();
  if (looking) return;
  if (useGallery.getState().installing) return toast({ kind: "info", text: "Another one is being added. Try again when it is done." });
  looking = true;
  let stopped = false;
  const stop = () => {
    stopped = true;
    void stopInstall();
  };
  toast({ kind: "info", sticky: true, text: `Getting ${listed(issues.map((i) => i.name))} from the gallery…`, action: { label: "Stop", run: stop } });
  const working = useEditor.getState().toasts.at(-1)?.id ?? 0;
  try {
    await fetchMissing(issues, () => stopped);
  } finally {
    looking = false;
    dismissToast(working);
  }
}

async function fetchMissing(issues: EffectIssue[], stopped: () => boolean) {
  const toast = useEditor.getState().toast;
  const fail = (text: string, install: boolean) => {
    const { title, detail } = galleryError(text, install);
    toast({ kind: "error", text: `${title}. ${detail}`.trim(), action: { label: "Try again", run: () => void getMissing(issues) } });
  };
  await loadGallery();
  if (stopped()) return;
  const { list, error } = useGallery.getState();
  if (!list) return fail(error ?? "GALLERY_FAILED:", false);
  const added: string[] = [];
  const gone: string[] = [];
  for (const id of new Set(issues.map((i) => i.plugin))) {
    if (stopped()) break;
    const names = issues.filter((i) => i.plugin === id).map((i) => i.name);
    const p = list.find((p) => p.id === id);
    if (!p) gone.push(...names);
    else if (!p.onlyLooks || !["available", "update", "installed"].includes(p.state)) {
      // It has a script, or replacing it takes the user's word: its page says what it does.
      useEditor.setState({ panelTab: "plugins" });
      showTab("gallery");
      return openGalleryPlugin(id);
    } else if (p.state === "installed") {
      const older = issues.find((i) => i.plugin === id && i.installed);
      if (older) toast({ kind: "info", text: `The gallery has version ${p.version} of ${older.name} too.` });
      else added.push(...names);
    } else if (await installGalleryPlugin(p, p.state === "available" ? null : p.state, true)) added.push(...names);
    else {
      const { failed } = useGallery.getState();
      if (failed) return fail(failed.text, true);
      break;
    }
  }
  if (added.length > 0) toast({ kind: "success", text: `Added ${listed(added)}.` });
  if (gone.length > 0) toast({ kind: "warning", text: `The gallery doesn't have ${listed(gone)}. Ask whoever made this project for the plugin.` });
}
