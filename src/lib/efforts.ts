/** How hard a model thinks, as the AI panel names it. The phone app shares it. */
export const EFFORTS: Record<string, { label: string; short: string; hint: string }> = {
  low: { label: "Low", short: "Low", hint: "Fastest, for small, clear changes." },
  medium: { label: "Medium", short: "Med", hint: "Quick, for most edits." },
  high: { label: "High", short: "High", hint: "Thinks longer, for a whole video." },
  xhigh: { label: "Extra high", short: "X-High", hint: "Thinks much longer, for tricky edits." },
  max: { label: "Max", short: "Max", hint: "Slowest, uses the most of your plan." },
};

export const effortLabel = (effort: string) => EFFORTS[effort]?.label ?? effort.charAt(0).toUpperCase() + effort.slice(1);
