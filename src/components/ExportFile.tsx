import { useEffect, useRef, useState } from "react";
import { sep } from "@tauri-apps/api/path";
import { Folder } from "lucide-react";
import { useEditor } from "../lib/store";
import { api, type ExportDestination } from "../lib/api";
import { chooseExportFolder, exportFolder, folderLabel, nameProblem, stemOf, watchDestination } from "../lib/exportFolder";
import { formatBytes } from "./ExportDialog";
import { Button, Checkbox, Notice } from "./ui";

export const FORM = "grid grid-cols-[96px_minmax(0,1fr)] items-center gap-x-4 gap-y-3.5";
export const EXPORT_LABEL = "text-[12px] font-medium text-muted";
export const FIELD = "flex h-8 min-w-0 items-center rounded-lg border bg-white/[.05] px-2.5 text-[13px] font-medium text-fg";
export const LINE = "border-white/[.08]";

export const fileOf = (path: string) => path.split(/[\\/]/).pop() || path;
export const folderOf = (path: string) => path.replace(/[\\/][^\\/]*$/, "");

/**
 * The file an export writes: its name, typed in the dialog without its extension, and the folder it goes to, with what
 * is already there. `defaultStem` names it until someone types; `restore` is the file an export asked for, which the
 * dialog shows again so Retry writes it again, over one already there when `replaceAgreed`. The form keeps that file
 * while the export starts again, until another `side` of the dialog or another project is another file.
 */
export function useExportFile(open: boolean, side: string, defaultStem: string, ext: string, restore: string | null = null, replaceAgreed = false) {
  const project = useEditor((s) => s.snap?.path);
  const [typed, setTyped] = useState<string | null>(null);
  const [folder, setFolder] = useState<string | null>(null);
  const [found, setFound] = useState<{ path: string; at: ExportDestination | null } | null>(null);
  const [replaceFor, setReplaceFor] = useState<string | null>(null);

  const filled = useRef<{ project: string | undefined; side: string; restored: boolean } | null>(null);
  useEffect(() => {
    if (open) return;
    filled.current = null;
    setFolder(null);
  }, [open]);
  useEffect(() => {
    if (!open) return;
    const before = filled.current;
    if (!restore && before && before.project === project && (!before.restored || before.side === side)) return;
    const now = { project, side, restored: !!restore };
    filled.current = now;
    setReplaceFor(replaceAgreed ? restore : null);
    setTyped(restore && fileOf(restore).replace(/\.[^.]*$/, ""));
    setFolder(restore && folderOf(restore));
    if (!restore) void exportFolder().then((f) => filled.current === now && setFolder((chosen) => chosen ?? f));
  }, [open, project, side, restore, replaceAgreed]);

  const stem = typed ?? defaultStem;
  const problem = nameProblem(stemOf(stem, ext)) ?? (folder ? null : "Choose a folder to save it in.");
  const path = !problem && folder ? `${folder.replace(/[\\/]+$/, "")}${sep()}${stemOf(stem, ext)}.${ext}` : null;

  useEffect(() => (open ? watchDestination(path, (asked, at) => setFound({ path: asked, at })) : undefined), [open, path]);

  const existing = found && found.path === path ? found.at : undefined;
  return {
    stem,
    setStem: setTyped,
    folder,
    path,
    problem,
    existing,
    replace: !!path && replaceFor === path,
    setReplace: (on: boolean) => setReplaceFor(on ? path : null),
    chooseFolder: async () => {
      const picked = await chooseExportFolder(folder);
      if (picked) setFolder(picked);
      return picked;
    },
    recheck: (file: string) => {
      const fallback = { bytes: 0, modifiedMs: null };
      setFound({ path: file, at: fallback });
      api.exportDestination(file).then(
        (at) => setFound((now) => (now?.path === file ? { path: file, at: at ?? fallback } : now)),
        () => {},
      );
    },
  };
}

export type ExportFile = ReturnType<typeof useExportFile>;

/** The File name and Save to rows of a form in the Export dialog, and the notice when the file is already there. */
export function ExportFileRows({ file, ext, onEnter, disabled = false }: { file: ExportFile; ext: string; onEnter: () => void; disabled?: boolean }) {
  const input = useRef<HTMLInputElement>(null);
  const where = file.folder ? folderLabel(file.folder) : null;
  const name = `${stemOf(file.stem, ext) || file.stem}.${ext}`;
  const at = file.existing;
  return (
    <>
      <label htmlFor="export-file-name" className={EXPORT_LABEL}>
        File name
      </label>
      <div
        className={`${FIELD} cursor-text gap-0.5 ${
          file.problem && file.folder ? "border-danger" : at && file.path && !file.replace ? "border-warn" : `${LINE} focus-within:border-accent focus-within:shadow-[0_0_0_0.5px_var(--color-accent)]`
        }`}
        onPointerDown={(e) => {
          if (e.target === e.currentTarget) {
            e.preventDefault();
            input.current?.focus();
          }
        }}
      >
        <span className="inline-grid min-w-0 max-w-full">
          <span aria-hidden className="invisible col-start-1 row-start-1 overflow-hidden whitespace-pre">
            {file.stem || " "}
          </span>
          <input
            ref={input}
            id="export-file-name"
            data-file-name
            data-autofocus
            size={1}
            spellCheck={false}
            autoComplete="off"
            disabled={disabled}
            value={file.stem}
            onFocus={(e) => e.currentTarget.select()}
            onChange={(e) => file.setStem(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") {
                e.preventDefault();
                onEnter();
              }
            }}
            aria-invalid={!!file.problem && !!file.folder}
            aria-describedby={file.problem && file.folder ? "export-file-problem" : undefined}
            className="col-start-1 row-start-1 w-0 min-w-full bg-transparent font-medium text-fg outline-none"
          />
        </span>
        <span className="shrink-0 text-muted" aria-hidden>
          .{ext}
        </span>
      </div>
      {file.problem && file.folder && (
        <p id="export-file-problem" className="col-start-2 -mt-1.5 text-[12px] text-danger">
          {file.problem}
        </p>
      )}
      <span className={EXPORT_LABEL}>Save to</span>
      <div className="flex min-w-0 items-center gap-4">
        <div className={`${FIELD} ${LINE} flex-1 gap-2`} title={file.folder ?? undefined}>
          <Folder size={15} className="shrink-0 text-muted" />
          {where ? (
            <>
              <span className="shrink-0">{where.name}</span>
              <span className="timecode min-w-0 truncate text-[12px] font-medium text-muted">{where.path}</span>
            </>
          ) : (
            <span className="text-muted">No folder chosen</span>
          )}
        </div>
        <Button variant="plain" className="shrink-0 border border-white/[.08] px-3" disabled={disabled} onClick={() => void file.chooseFolder()}>
          Change…
        </Button>
      </div>
      {at && file.path && (
        <div className="col-span-2">
          <Notice kind="warn">
            <span className="break-words">
              {name} is already in {where?.name}. Rename it, or allow replacing.
            </span>
            <Checkbox
              label={`Replace the existing file${at.modifiedMs || at.bytes ? ` (${[at.modifiedMs && savedOn(at.modifiedMs), at.bytes && formatBytes(at.bytes)].filter(Boolean).join(", ")})` : ""}`}
              checked={file.replace}
              disabled={disabled}
              onChange={file.setReplace}
            />
          </Notice>
        </div>
      )}
    </>
  );
}

const DAY_MONTH = new Intl.DateTimeFormat("en-GB", { day: "numeric", month: "short" });

function savedOn(ms: number) {
  return `saved ${DAY_MONTH.format(ms)}`;
}

export const REPLACE_FIRST = "Rename the file or allow replacing";
