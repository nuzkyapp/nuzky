/** The JSON kept in localStorage under `key`, or null when there is none or it is damaged. */
export function stored<T>(key: string): T | null {
  try {
    return JSON.parse(localStorage.getItem(key) ?? "null") as T | null;
  } catch {
    return null;
  }
}
