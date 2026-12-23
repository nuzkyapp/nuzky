import { useEffect, useRef, useState } from "react";
import { X } from "lucide-react";
import { api, errorText, plainError } from "../../lib/api";
import { changeStyle, useStyle } from "../../lib/style";
import { REWRITTEN, rewrittenNews } from "../../lib/styleText";
import { useEditor } from "../../lib/store";
import type { StyleView } from "../../lib/types";
import { StyleDiff } from "../HistoryDialog";
import { Button, IconButton, trapTab } from "../ui";

const KEY = "nuzky.styleRewritten";
const closedVersion = () => Number(localStorage.getItem(KEY) ?? 0);

/** Tells that Nuzky rewrote the style by itself after an update, until the creator closes it or puts the style back. */
export function RewrittenCard({ view }: { view: StyleView }) {
  const [closed, setClosed] = useState(closedVersion);
  const [comparing, setComparing] = useState(false);
  const news = rewrittenNews(view, closed);
  if (!news) return null;
  const putBack = async () => {
    const now = view.version;
    if (!(await changeStyle({ type: "restore", index: news.before }))) return;
    setComparing(false);
    useEditor.getState().toast({
      kind: "success",
      text: "Your style is as it was before",
      action: { label: "Undo", run: () => void changeStyle({ type: "restore", index: now }) },
    });
  };
  return (
    <section aria-labelledby="style-rewritten-title" className="flex flex-col gap-3 rounded-xl bg-white/[.055] px-3.5 py-3 shadow-[inset_0_0_0_1px_rgb(255_255_255/.06)]">
      <div className="flex items-start gap-3">
        <div className="flex min-w-0 flex-1 flex-col gap-0.5">
          <h2 id="style-rewritten-title" className="text-[13px] font-medium text-fg">
            {REWRITTEN.title}
          </h2>
          <p className="text-[12px] text-muted">{REWRITTEN.detail}</p>
        </div>
        <IconButton
          label="Close"
          onClick={() => {
            localStorage.setItem(KEY, String(news.version));
            setClosed(news.version);
          }}
        >
          <X size={14} />
        </IconButton>
      </div>
      <div className="flex flex-wrap gap-2">
        <Button pill onClick={() => setComparing(true)}>
          See what changed
        </Button>
        <Button pill onClick={() => void putBack()}>
          Put it back
        </Button>
      </div>
      {comparing && <Compare before={news.before} onPutBack={() => void putBack()} onClose={() => setComparing(false)} />}
    </section>
  );
}

/** EDIT.md as it was before beside how it is now, line by line. */
function Compare({ before, onPutBack, onClose }: { before: number; onPutBack: () => void; onClose: () => void }) {
  const now = useStyle((s) => s.view?.text ?? null);
  const [was, setWas] = useState<{ text: string | null } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const dialog = useRef<HTMLDivElement>(null);
  useEffect(() => dialog.current?.focus(), []);
  useEffect(() => {
    let live = true;
    api.styleVersion(before).then(
      (text) => live && setWas({ text }),
      (e) => live && setError(plainError(errorText(e))),
    );
    return () => {
      live = false;
    };
  }, [before]);
  return (
    <div data-exit className="fixed inset-0 z-[100] flex items-center justify-center scrim-in bg-black/55" onPointerDown={(e) => e.target === e.currentTarget && onClose()}>
      <div
        ref={dialog}
        role="dialog"
        aria-modal="true"
        aria-labelledby="style-compare-title"
        tabIndex={-1}
        onKeyDown={(e) => {
          trapTab(e);
          if (e.key !== "Escape") return;
          e.stopPropagation();
          onClose();
        }}
        className="overlay overlay-solid flex h-[min(720px,calc(100vh-64px))] w-[min(860px,calc(100vw-64px))] flex-col rounded-[20px] p-6 outline-none dialog-in"
      >
        <h2 id="style-compare-title" className="text-[17px] font-semibold leading-[22px] tracking-[-0.025em]">
          What changed in your style
        </h2>
        <p className="mt-1 text-[12px] text-muted">Red lines are gone, green lines are new.</p>
        <div className="mt-4 min-h-0 flex-1 overflow-y-auto rounded-xl bg-black/25 py-3">
          {error ? (
            <p role="alert" className="px-3.5 text-[12px] text-fg">
              The version from before couldn't be read: {error}
            </p>
          ) : (
            was && <StyleDiff then={now} now={was.text} />
          )}
        </div>
        <div className="mt-5 flex justify-end gap-2">
          <Button pill onClick={onPutBack}>
            Put it back
          </Button>
          <Button pill variant="primary" onClick={onClose}>
            Keep it
          </Button>
        </div>
      </div>
    </div>
  );
}
