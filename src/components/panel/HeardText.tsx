import { memo, useEffect, useLayoutEffect, useMemo, useRef } from "react";
import { useHeard } from "../../lib/speech";
import { useEditor } from "../../lib/store";
import { formatTime } from "../../lib/time";
import { openTimelineOf } from "../../lib/timelineViews";
import { paragraphs } from "../../lib/transcript";
import { joinWords } from "../../lib/writing";
import type { HeardWord } from "../../lib/types";

/** Scrolled this close to the end, the text stays at the end as it grows. */
const AT_END_PX = 24;

const NONE: HeardWord[] = [];

/** The words recognised so far in the open timeline. */
export function useHeardWords(): HeardWord[] {
  const epoch = useEditor((s) => s.snap?.sessionEpoch);
  const timeline = useEditor((s) => openTimelineOf(s.snap)?.id);
  return useHeard((s) => (s.epoch === epoch && s.timelineId === timeline ? s.words : NONE));
}

const Paragraph = memo(function Paragraph({ startUs, text }: { startUs: number; text: string }) {
  return (
    <div className="mb-3 grid grid-cols-[40px_1fr] text-[13px] leading-[22px] text-fg/90">
      <span className="tabular text-[11px] text-muted">{formatTime(startUs, false)}</span>
      <p>{text}</p>
    </div>
  );
});

/** The transcript as it is being recognised, laid out as it will read once it is ready. Read only until then. */
export function HeardText({ words }: { words: HeardWord[] }) {
  const box = useRef<HTMLDivElement>(null);
  const follows = useRef(true);
  const paras = useMemo(() => {
    const said = words.map((w) => ({ ...w, kind: "word" }));
    return paragraphs(said).map(([from, to]) => ({ from, startUs: words[from].startUs, text: joinWords(words.slice(from, to).map((w) => w.text)) }));
  }, [words]);
  const toEnd = () => {
    if (box.current && follows.current) box.current.scrollTop = box.current.scrollHeight;
  };
  useLayoutEffect(toEnd, [paras]);
  useEffect(() => {
    const observer = new ResizeObserver(toEnd);
    if (box.current) observer.observe(box.current);
    return () => observer.disconnect();
  }, []);
  return (
    <div
      ref={box}
      role="region"
      aria-label="Recognised so far"
      aria-busy
      tabIndex={0}
      onScroll={(e) => {
        const { scrollHeight, scrollTop, clientHeight } = e.currentTarget;
        follows.current = scrollHeight - scrollTop - clientHeight < AT_END_PX;
      }}
      className="min-h-0 flex-1 overflow-y-auto [@media(max-height:820px)]:min-h-[72px] border-t border-white/[.07] p-3.5 select-text"
    >
      {paras.map((p) => (
        <Paragraph key={p.from} startUs={p.startUs} text={p.text} />
      ))}
    </div>
  );
}
