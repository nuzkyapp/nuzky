/** Accepts "12,5", "50 %" and "-3" alike. */
export const parseNumber = (s: string) => Number(s.replace(",", ".").replace(/[^\d.+-]/g, "") || "x");
