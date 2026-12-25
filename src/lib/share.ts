/**
 * `next` with every part that equals the same part of `prev` replaced by that part, so what did not change keeps its
 * identity and memoized components and caches keyed by it hold. Items of a list with ids are matched by id.
 */
export function share<T>(prev: unknown, next: T): T {
  if (Object.is(prev, next) || typeof prev !== "object" || typeof next !== "object" || prev === null || next === null) return Object.is(prev, next) ? (prev as T) : next;
  if (Array.isArray(next)) {
    if (!Array.isArray(prev)) return next;
    const byId = next.length > 0 && typeof next[0]?.id === "string" ? new Map(prev.map((p) => [p?.id, p])) : null;
    let same = prev.length === next.length;
    for (let i = 0; i < next.length; i++) {
      const n = next[i];
      const p = prev[i]?.id === n?.id ? prev[i] : byId?.get(n.id);
      next[i] = share(p, n);
      same &&= next[i] === prev[i];
    }
    return same ? (prev as T) : next;
  }
  if (Array.isArray(prev)) return next;
  const [p, n] = [prev as Record<string, unknown>, next as Record<string, unknown>];
  const keys = Object.keys(n);
  let same = Object.keys(p).length === keys.length;
  for (const k of keys) {
    n[k] = share(p[k], n[k]);
    same &&= n[k] === p[k];
  }
  return same ? (prev as T) : next;
}
