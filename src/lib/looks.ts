import { NO_ADJUST, sameAdjust } from "./presets";
import type { Adjust, Clip, EditCmd, LogProfile, Lut, Project } from "./types";

/** A LUT of the user's library (crates/core/src/luts.rs). */
export interface LutInfo {
  id: string;
  name: string;
}

type Profile = { id: Exclude<LogProfile, "none">; label: string; name: string; recordedOn?: string };

/** The camera log profiles Nuzky converts (crates/engine/src/color.rs), grouped as the Filters tab lists them. */
export const LOG_GROUPS: { name: string; profiles: Profile[] }[] = [
  {
    name: "Phones",
    profiles: [
      { id: "appleLog", label: "Apple Log", name: "Apple Log", recordedOn: "iPhone 15 Pro and 16 Pro" },
      { id: "appleLog2", label: "Apple Log 2", name: "Apple Log 2", recordedOn: "iPhone 17 Pro and later" },
      { id: "xiaomiLog", label: "Xiaomi Log", name: "Xiaomi Log" },
    ],
  },
  {
    name: "Sony",
    profiles: [
      { id: "sLog3Cine", label: "S-Log3 Cine", name: "Sony S-Log3 · S-Gamut3.Cine" },
      { id: "sLog3", label: "S-Log3", name: "Sony S-Log3 · S-Gamut3" },
      { id: "sLog2", label: "S-Log2", name: "Sony S-Log2" },
    ],
  },
  {
    name: "Canon",
    profiles: [
      { id: "canonLog3", label: "Canon Log 3", name: "Canon Log 3" },
      { id: "canonLog2", label: "Canon Log 2", name: "Canon Log 2" },
    ],
  },
  {
    name: "Panasonic, Fujifilm, Nikon, Leica",
    profiles: [
      { id: "vLog", label: "V-Log", name: "Panasonic V-Log" },
      { id: "fLog", label: "F-Log", name: "Fujifilm F-Log" },
      { id: "fLog2", label: "F-Log2", name: "Fujifilm F-Log2" },
      { id: "nLog", label: "N-Log", name: "Nikon N-Log" },
      { id: "lLog", label: "L-Log", name: "Leica L-Log" },
    ],
  },
  {
    name: "DJI, Blackmagic, ARRI",
    profiles: [
      { id: "dLog", label: "D-Log", name: "DJI D-Log" },
      { id: "blackmagicFilm5", label: "Blackmagic", name: "Blackmagic Film Gen 5" },
      { id: "logC3", label: "LogC3", name: "ARRI LogC3" },
      { id: "logC4", label: "LogC4", name: "ARRI LogC4" },
    ],
  },
];

export const LOG_PROFILES = LOG_GROUPS.flatMap((g) => g.profiles);

/** The profiles Log footage shows until Show all: the phones and the cameras creators use most. */
export const COMMON_PROFILES: LogProfile[] = ["appleLog", "appleLog2", "xiaomiLog", "sLog3Cine", "canonLog3", "vLog"];

export const profileOf = (log: LogProfile) => LOG_PROFILES.find((p) => p.id === log);

export const lutOf = (lut: Lut | undefined) => (lut?.type === "file" ? lut : null);

/** What a clip with colour of its own has: a video, an image or an adjustment layer, which has no camera footage. */
export function lookOf({ content }: Clip): { adjust: Adjust; lut: Lut; log: LogProfile } | null {
  if (content.type !== "media" && content.type !== "adjustment") return null;
  return { adjust: content.adjust, lut: content.lut ?? { type: "none" }, log: (content.type === "media" && content.log) || "none" };
}

/** Puts the LUT on the clip, keeping the strength of a LUT it has. */
export function lutEdit(clip: Clip, lut: LutInfo): EditCmd {
  return { type: "updateClip", clipId: clip.id, lut: { type: "file", id: lut.id, name: lut.name, strength: lutOf(lookOf(clip)?.lut)?.strength ?? 1 } };
}

/** Whether any clip has a log profile, a LUT, a filter or adjustments, so there is a before and an after to compare. */
export const isGraded = (project: Project) =>
  project.tracks.some((t) =>
    t.clips.some((c) => {
      const look = lookOf(c);
      return !!look && (!sameAdjust(look.adjust, NO_ADJUST) || look.log !== "none" || look.lut.type === "file");
    }),
  );
