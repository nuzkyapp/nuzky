import type { TemplateInfo } from "./types";

/** `name`, or with the first number that makes it free among the user's templates. */
export function freeTemplateName(name: string, list: TemplateInfo[] | null): string {
  const taken = new Set((list ?? []).filter((t) => !t.builtIn).map((t) => t.name.toLowerCase()));
  for (let n = 1; ; n++) {
    const free = n === 1 ? name : `${name} ${n}`;
    if (!taken.has(free.toLowerCase())) return free;
  }
}
