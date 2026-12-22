/**
 * The little Markdown agents write, read into plain parts: paragraphs, lists, tables, code blocks, headings, bold,
 * italics, inline code and links. The panels draw the parts themselves, so nothing an agent writes becomes HTML. The
 * phone app shares it, so it imports nothing of Tauri, the store or the DOM.
 */
export type Inline =
  | string
  | { kind: "strong"; text: string }
  | { kind: "em"; text: string }
  | { kind: "code"; text: string }
  /** `dest` as written, `text` with Markdown of its own. */
  | { kind: "link"; text: string; dest: string };

export type Align = "left" | "center" | "right";

export type Block =
  | { kind: "code"; text: string }
  | { kind: "table"; head: string[]; rows: string[][]; align: Align[] }
  /** `start`: the first number of a numbered list, null for bullets. */
  | { kind: "list"; items: string[]; start: number | null }
  | { kind: "text"; text: string; heading: boolean };

const ITEM = /^\s*([-*•]|\d+[.)])\s+/;
const DIVIDER = /^:?-+:?$/;

export function blocks(text: string): Block[] {
  const found: Block[] = [];
  const lines = text.replace(/\r\n/g, "\n").split("\n");
  let i = 0;
  while (i < lines.length) {
    const line = lines[i];
    if (line.trim() === "") {
      i++;
    } else if (line.startsWith("```")) {
      const code: string[] = [];
      for (i++; i < lines.length && !lines[i].startsWith("```"); i++) code.push(lines[i]);
      i++;
      found.push({ kind: "code", text: code.join("\n") });
    } else if (tableAt(lines, i)) {
      const head = cells(line);
      const align = cells(lines[i + 1]).map((d): Align => (d.endsWith(":") ? (d.startsWith(":") ? "center" : "right") : "left"));
      const rows: string[][] = [];
      for (i += 2; i < lines.length && lines[i].includes("|") && !ITEM.test(lines[i]); i++) rows.push(cells(lines[i]));
      found.push({ kind: "table", head, rows, align });
    } else if (ITEM.test(line)) {
      const ordered = /^\s*\d/.test(line);
      const items: string[] = [];
      let indent = 0;
      while (i < lines.length) {
        const marker = ITEM.exec(lines[i]);
        if (marker) {
          indent = marker[0].length;
          items.push(lines[i++].slice(indent));
        } else if (/^\s+\S/.test(lines[i])) {
          // A wrapped line joins the item's text; a line indented past it is code and keeps its line and indent.
          const deeper = lines[i].search(/\S/) > indent;
          items[items.length - 1] += deeper ? "\n" + lines[i++].slice(indent) : " " + lines[i++].trim();
        } else {
          // Agents write loose lists, with a blank line between items.
          let next = i;
          while (next < lines.length && lines[next].trim() === "") next++;
          if (next === i || next === lines.length || !ITEM.test(lines[next]) || /^\s*\d/.test(lines[next]) !== ordered) break;
          i = next;
        }
      }
      found.push({ kind: "list", items, start: ordered ? parseInt(line, 10) : null });
    } else {
      const para: string[] = [];
      for (; i < lines.length && lines[i].trim() !== "" && !lines[i].startsWith("```") && !ITEM.test(lines[i]) && !tableAt(lines, i); i++) para.push(lines[i]);
      found.push({ kind: "text", text: para.map((p) => p.replace(/^#{1,6}\s+/, "")).join("\n"), heading: /^#{1,6}\s+/.test(para[0]) });
    }
  }
  return found;
}

/** A table starts with a row of cells and, under it, a divider row with as many cells, such as `|---|:--:|`. */
function tableAt(lines: string[], i: number): boolean {
  if (!lines[i].includes("|") || !lines[i + 1]?.includes("|")) return false;
  const divider = cells(lines[i + 1]);
  return divider.length === cells(lines[i]).length && divider.every((d) => DIVIDER.test(d));
}

/** A table row's cells, split at each `|` but an escaped `\|`, without the pipes at the row's ends. */
function cells(row: string): string[] {
  const out = [""];
  const s = row.trim().replace(/^\|/, "");
  for (let k = 0; k < s.length; k++) {
    if (s[k] === "\\" && s[k + 1] === "|") out[out.length - 1] += s[++k];
    else if (s[k] === "|") out.push("");
    else out[out.length - 1] += s[k];
  }
  if (out.length > 1 && out[out.length - 1] === "") out.pop();
  return out.map((c) => c.trim());
}

/** The file a link's destination names on this device: an absolute path, in angle brackets when it has spaces, or a file:// URL. */
export function localFile(dest: string): string | null {
  let path = dest.replace(/^<(.*)>$/, "$1");
  if (path.startsWith("file:")) {
    try {
      const url = new URL(path);
      if (url.hostname && url.hostname !== "localhost") return null;
      path = decodeURIComponent(url.pathname).replace(/^\/([A-Za-z]:)/, "$1");
    } catch {
      return null;
    }
  }
  // Two slashes at the start are a network share on Windows, which revealing would reach.
  return /^(\/(?![\\/])|[A-Za-z]:[\\/])/.test(path) ? path : null;
}

/** The address a link that names no file shows after its text. */
export const linkAddress = (dest: string) => dest.replace(/^<(.*)>$/, "$1");

/** Bold, italics, inline code and links in one line of text. */
export function inline(text: string): Inline[] {
  const out: Inline[] = [];
  const re = /(\[[^\]\n]+\]\((?:<[^>\n]+>|(?:[^()\n]|\([^()\n]*\))+)\)|`[^`]+`|\*\*[^*]+\*\*|__[^_]+__|\*[^*\s][^*]*\*|_[^_\s][^_]*_)/g;
  let last = 0;
  for (const m of text.matchAll(re)) {
    if (m.index! > last) out.push(text.slice(last, m.index));
    const t = m[0];
    const link = t.startsWith("[") ? /^\[([^\]\n]+)\]\((.+)\)$/.exec(t)! : null;
    if (link) out.push({ kind: "link", text: link[1], dest: link[2] });
    else if (t.startsWith("`")) out.push({ kind: "code", text: t.slice(1, -1) });
    else if (t.startsWith("**") || t.startsWith("__")) out.push({ kind: "strong", text: t.slice(2, -2) });
    else out.push({ kind: "em", text: t.slice(1, -1) });
    last = m.index! + t.length;
  }
  if (last < text.length) out.push(text.slice(last));
  return out;
}
