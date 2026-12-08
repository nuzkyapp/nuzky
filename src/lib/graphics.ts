/** The name a motion graphic's scene gives itself, as Nuzky shows it on the timeline and in the inspector. */
export function graphicName(scene: unknown) {
  const name = scene && typeof scene === "object" && "name" in scene ? scene.name : undefined;
  return typeof name === "string" && name.trim() ? name : "Graphic";
}
