/** A ratio's shape, as in the New project menu and on the first start. */
export function FormatShape({ width, height, size }: { width: number; height: number; size: number }) {
  const scale = size / Math.max(width, height);
  return <span className="inline-block rounded-[2px] border-[1.5px] border-current" style={{ width: Math.round(width * scale), height: Math.round(height * scale) }} />;
}
