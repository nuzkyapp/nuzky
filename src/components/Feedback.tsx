import { useState } from "react";
import { AtSign, Bug, ClipboardCopy, FolderOpen, Lightbulb, MessageSquareHeart } from "lucide-react";
import { api, errorText, type FeedbackKind } from "../lib/api";
import { copyDiagnostics, openLogs, reportBug } from "../lib/diagnostics";
import { useEditor } from "../lib/store";
import { IconButton, Menu, type MenuEntry } from "./ui";

function open(kind: FeedbackKind) {
  api.openFeedback(kind).catch((e) => useEditor.getState().toast({ kind: "error", text: `Couldn't open the browser: ${errorText(e)}` }));
}

/**
 * Report a bug… asks what happened, then opens the GitHub issue form with it and a summary filled in and saves the whole
 * report to attach; Share an idea… opens its form with the version. Nothing is sent until the user submits the form.
 */
const feedbackMenu = (): MenuEntry[] => [
  { label: "Report a bug…", icon: <Bug size={15} />, run: reportBug },
  { label: "Share an idea…", icon: <Lightbulb size={15} />, run: () => open("idea") },
  "separator",
  { label: "Copy diagnostics", icon: <ClipboardCopy size={15} />, run: () => void copyDiagnostics() },
  { label: "Open logs folder", icon: <FolderOpen size={15} />, run: openLogs },
  "separator",
  { label: "Message me on X…", icon: <AtSign size={15} />, run: () => open("message") },
];

export function FeedbackButton() {
  const [menu, setMenu] = useState<{ at: { x: number; y: number }; keyboard: boolean; back: HTMLElement } | null>(null);
  return (
    <>
      {/* An icon in the top bar's capsule beside Edit from your phone, in the editor and on the home screen. */}
      <IconButton
        round
        label="Send feedback"
        data-feedback
        aria-haspopup="menu"
        aria-expanded={!!menu}
        onClick={(e) => {
          const r = e.currentTarget.getBoundingClientRect();
          setMenu({ at: { x: r.left, y: r.bottom + 6 }, keyboard: e.detail === 0, back: e.currentTarget });
        }}
        className={menu ? "bg-white/[.13]" : ""}
      >
        <MessageSquareHeart size={17} />
      </IconButton>
      {menu && (
        <Menu
          items={feedbackMenu()}
          at={menu.at}
          label="Send feedback"
          keyboard={menu.keyboard}
          onClose={() => {
            menu.back.focus();
            setMenu(null);
          }}
        />
      )}
    </>
  );
}

/** Under a failure: the log says what went wrong, for a bug report. */
export function LogsButton() {
  return (
    <button type="button" onClick={openLogs} className="-mx-1.5 rounded-md px-1.5 py-0.5 text-[12px] font-semibold text-accent transition-colors duration-[120ms] ease-out hover:bg-white/[.08]">
      Open logs folder
    </button>
  );
}
