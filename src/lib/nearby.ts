import { listen } from "@tauri-apps/api/event";
import { create } from "zustand";
import { api, errorText, plainError } from "./api";
import { forgetFonts } from "./fonts";
import { makeWay, refreshLibrary, useLibrary } from "./library";
import { useEditor } from "./store";
import type { NearbyStatus } from "./types";

/** The person's projects on their phone, which the backend keeps the same as here (crates/core/src/nearby). */
type Nearby = {
  status: NearbyStatus | null;
  /** Pictures of projects on their way here, by id, as data URLs. */
  posters: Record<string, string>;
};

export const useNearby = create<Nearby>(() => ({ status: null, posters: {} }));

const failed = (e: unknown) => useEditor.getState().toast({ kind: "error", text: plainError(errorText(e)) });

export const pausing = (on: boolean) => void api.nearbyCopy(!on).catch(failed);

/** Takes the open project back from the phone. */
export const editHere = () => void api.nearbyEditHere().catch(failed);

const asked = new Set<string>();

function show(status: NearbyStatus) {
  useNearby.setState({ status });
  for (const p of status.there) {
    const key = `${p.id}:${p.hash}`;
    if (asked.has(key)) continue;
    asked.add(key);
    api.nearbyPoster(p.id).then(
      (url) => (url ? useNearby.setState((s) => ({ posters: { ...s.posters, [p.id]: url } })) : asked.delete(key)),
      () => asked.delete(key),
    );
  }
}

/** The phones connected now. */
export const phonesHere = (status: NearbyStatus | null) => status?.devices.filter((d) => d.kind === "phone" && d.here) ?? [];

export function timeLeft(seconds: number | null) {
  if (seconds === null) return null;
  if (seconds < 60) return "less than a minute left";
  const minutes = Math.round(seconds / 60);
  return minutes < 60 ? `about ${minutes} min left` : `about ${Math.round(minutes / 60)} h left`;
}

/** Reads it again, as an edit made here since takes a project's "Edited on" away. */
export const refreshNearby = () => void api.nearbyStatus().then(show, () => {});

export function listenNearby() {
  refreshNearby();
  const offs = [
    listen<NearbyStatus>("nearby-changed", (e) => show(e.payload)),
    listen("nearby-projects", () => {
      forgetFonts();
      if (useLibrary.getState().projects) void refreshLibrary();
    }),
    listen<string>("nearby-leave", (e) => void makeWay(e.payload)),
    listen<string>("nearby-trashed", (e) => useEditor.getState().toast({ kind: "info", text: `“${e.payload}” was deleted on your phone, so it moved to the Trash here too.` })),
  ];
  return () => offs.forEach((p) => p.then((off) => off()));
}
