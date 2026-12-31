/**
 * The line of a sound's fade over its clip, from the clip's side `x` over `run` px, negative at the clip's end. It bends
 * because the waveform's bars are in decibels, where a linear fade rises fast and then flattens.
 */
export const fadeCurve = (x: number, run: number, h: number) => `M${x} ${h}C${x + 0.278 * run} ${0.414 * h} ${x + 0.556 * run} ${0.069 * h} ${x + run} 0`;

/** The part above that line: how much quieter the sound plays there. */
export const fadeShade = (x: number, run: number, h: number) => `M${x} 0H${x + run}C${x + 0.556 * run} ${0.069 * h} ${x + 0.278 * run} ${0.414 * h} ${x} ${h}Z`;
