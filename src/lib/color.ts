import { useEffect, useState } from "react";
import { create } from "zustand";
import { pickFiles } from "./pick";
import { api, errorText, plainError } from "./api";
import { editClip, findClip, useEditor } from "./store";
import { lutEdit, type LutInfo } from "./looks";
import type { Clip, LogProfile } from "./types";
import { TRASH } from "./system";

export * from "./looks";

/** A look a Filters tile shows: a log profile, then a LUT of the library at a strength. */
export interface ColorLook {
  log: LogProfile;
  lut: string | null;
  strength: number;
}

/** The user's LUT library, read when the Filters tab first needs it and after each import or removal. */
/** `kept`: the ids of every LUT clips can play with here, those of teams too, which the person's own `list` leaves out. */
export const useLuts = create<{ list: LutInfo[] | null; kept: string[]; error: string | null }>(() => ({ list: null, kept: [], error: null }));

export async function loadLuts() {
  try {
    const [list, kept] = await Promise.all([api.listLuts(), api.keptLuts()]);
    useLuts.setState({ list, kept });
  } catch (e) {
    useLuts.setState({ list: [] });
    useEditor.getState().toast({ kind: "error", text: `Couldn't read your LUTs: ${plainError(errorText(e))}` });
  }
}

/** The one video, image or adjustment clip selected, if any. */
export function pictureClip(): Clip | null {
  const s = useEditor.getState();
  if (!s.snap || s.selection.length !== 1) return null;
  const found = findClip(s.snap.project, s.selection[0]);
  const c = found?.clip.content;
  if (found && c?.type === "adjustment") return found.clip;
  const asset = c?.type === "media" ? s.snap.project.assets.find((a) => a.id === c.assetId) : undefined;
  return found && c?.type === "media" && asset && asset.kind !== "audio" ? found.clip : null;
}

/** Puts the LUT on the clip, keeping the strength of a LUT it has; one undo step. */
export function applyLut(clipId: string, lut: LutInfo) {
  return editClip(clipId, (clip) => lutEdit(clip, lut));
}

/**
 * Copies each `.cube` file into the library and puts the last one that reads on the selected video or image clip.
 * A file Nuzky can't use leaves the library and the clip as they were and says why in the Filters tab.
 */
export async function importLutPaths(paths: string[]) {
  useLuts.setState({ error: null });
  let added: LutInfo | null = null;
  for (const path of paths) {
    try {
      added = await api.importLut(path);
    } catch (e) {
      const name = path.split(/[\\/]/).pop() ?? path;
      useLuts.setState({ error: `Couldn't import “${name}”. ${plainError(errorText(e))}` });
    }
  }
  await loadLuts();
  const clip = pictureClip();
  if (added && clip) await applyLut(clip.id, added);
}

export async function pickAndImportLut() {
  const picked = await pickFiles({ multiple: true, filters: [{ name: "LUT", extensions: ["cube", "CUBE"] }] });
  if (picked && picked.length > 0) await importLutPaths(Array.isArray(picked) ? picked : [picked]);
}

export async function removeLut(lut: LutInfo) {
  try {
    await api.removeLut(lut.id);
    useEditor.getState().toast({ kind: "info", text: `Moved “${lut.name}” to the ${TRASH}. Clips with it play without it.` });
  } catch (e) {
    useEditor.getState().toast({ kind: "error", text: `Couldn't remove “${lut.name}”: ${plainError(errorText(e))}` });
  }
  await loadLuts();
}

const lookKey = (l: ColorLook) => `${l.log}:${l.lut ?? ""}:${l.strength}`;
/** Previews made this session, by asset and look; a few hundred small PNGs at most. */
const made = new Map<string, string | null>();

/** The asset's thumbnail in each look, made in one call when a look is new; `undefined` while it is being made. */
export function useColorPreviews(assetId: string | null, looks: ColorLook[]): (string | null | undefined)[] {
  const key = looks.map(lookKey).join("|");
  const [, setVersion] = useState(0);
  useEffect(() => {
    if (!assetId) return;
    const wanted = looks.filter((l) => !made.has(`${assetId}|${lookKey(l)}`));
    if (wanted.length === 0) return;
    if (made.size > 400) made.clear();
    let live = true;
    api
      .colorPreviews(assetId, wanted)
      .then((urls) => {
        wanted.forEach((l, i) => made.set(`${assetId}|${lookKey(l)}`, urls?.[i] ?? null));
        if (live) setVersion((v) => v + 1);
      })
      .catch((e) => {
        console.warn("Filters tile previews failed", e);
        wanted.forEach((l) => made.set(`${assetId}|${lookKey(l)}`, null));
        if (live) setVersion((v) => v + 1);
      });
    return () => {
      live = false;
    };
    // `key` stands for `looks`, which is a new array on every render.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [assetId, key]);
  return looks.map((l) => (assetId ? made.get(`${assetId}|${lookKey(l)}`) : null));
}
