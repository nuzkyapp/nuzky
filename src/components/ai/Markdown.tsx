import { Fragment, type ReactNode } from "react";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { blocks, inline, linkAddress, localFile, type Block } from "../../lib/markdown";
import { useEditor } from "../../lib/store";

/**
 * What an agent wrote in Markdown (`src/lib/markdown.ts`). A link to a file on this computer shows the file in its
 * folder; any other shows its address after the text.
 */
export function Markdown({ text }: { text: string }) {
  return (
    <div className="flex flex-col gap-2">
      {blocks(text).map((block, i) => (
        <Part key={i} block={block} />
      ))}
    </div>
  );
}

function Part({ block }: { block: Block }) {
  if (block.kind === "code") return <pre className="overflow-x-auto rounded-md bg-white/[.06] px-2 py-1.5 text-[12px] leading-[18px]">{block.text}</pre>;
  if (block.kind === "table") return <Table {...block} />;
  if (block.kind === "list") {
    const ordered = block.start !== null;
    const List = ordered ? "ol" : "ul";
    return (
      <List start={block.start ?? undefined} className={`flex flex-col gap-1 pl-5 ${ordered ? "list-decimal" : "list-disc"} marker:text-muted`}>
        {block.items.map((t, k) => (
          <li key={k} className="whitespace-pre-wrap">
            {inlineMarkdown(t)}
          </li>
        ))}
      </List>
    );
  }
  return <p className={`whitespace-pre-wrap ${block.heading ? "font-semibold text-fg" : ""}`}>{inlineMarkdown(block.text)}</p>;
}

const ALIGN = { left: "text-left", center: "text-center", right: "text-right" };

function Table({ head, rows, align }: Extract<Block, { kind: "table" }>) {
  const oneLine = head.map((h, c) => [h, ...rows.map((r) => r[c] ?? "")].every((t) => t.length <= 16));
  const cell = (c: number) => `pr-3 align-top last:pr-0 ${ALIGN[align[c]]} ${oneLine[c] ? "whitespace-nowrap" : ""}`;
  return (
    <div className="max-w-full overflow-x-auto">
      <table className="tabular w-full">
        <thead>
          <tr>
            {head.map((t, c) => (
              <th key={c} className={`${cell(c)} pb-1.5 text-[12px] font-medium text-muted`}>
                {inlineMarkdown(t)}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {rows.map((r, k) => (
            <tr key={k} className="border-t border-white/[.06]">
              {head.map((_, c) => (
                <td key={c} className={`${cell(c)} py-1.5`}>
                  {inlineMarkdown(r[c] ?? "")}
                </td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

function showFile(path: string) {
  revealItemInDir(path).catch(() =>
    useEditor.getState().toast({ kind: "error", text: `Can't find ${path.split(/[\\/]/).pop()}. Ask the AI where it saved it.` }),
  );
}

/** Bold, italics, inline code and links in one line of text, drawn as React text. */
export function inlineMarkdown(text: string): ReactNode[] {
  return inline(text).map((part, i) => {
    if (typeof part === "string") return part;
    if (part.kind === "strong") return <strong key={i} className="font-semibold text-fg">{part.text}</strong>;
    if (part.kind === "em") return <em key={i}>{part.text}</em>;
    if (part.kind === "code") return <code key={i} className="rounded bg-white/[.08] px-1 text-[12px]">{part.text}</code>;
    const file = localFile(part.dest);
    if (!file) return <Fragment key={i}>{inlineMarkdown(part.text)} ({linkAddress(part.dest)})</Fragment>;
    return (
      <button key={i} type="button" title={file} onClick={() => showFile(file)} className="text-left text-accent *:text-inherit hover:underline">
        {inlineMarkdown(part.text)}
      </button>
    );
  });
}
