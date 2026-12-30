import { useEffect, useState } from "react";
import { backToIntro, useIntro } from "../../lib/intro";
import { useEditor } from "../../lib/store";
import { Button } from "../ui";

/** How long the way back stands over the preview, unless the pointer or the keyboard is on it. */
const SHOWN_MS = 15_000;

/** Right after Skip: that nothing was lost, and the way back, until the next edit. Settings › General has it later too. */
export function IntroSkipped() {
  const skipped = useIntro((s) => s.skipped);
  const epoch = useEditor((s) => s.snap?.sessionEpoch);
  const [held, setHeld] = useState(false);
  useEffect(() => {
    if (!skipped || held) return;
    const timer = window.setTimeout(() => useIntro.setState({ skipped: null }), SHOWN_MS);
    return () => window.clearTimeout(timer);
  }, [skipped, held]);
  if (!skipped || skipped.epoch !== epoch) return null;
  return (
    <div
      data-exit
      data-intro-skipped
      role="status"
      onPointerEnter={() => setHeld(true)}
      onPointerLeave={() => setHeld(false)}
      onFocus={() => setHeld(true)}
      onBlur={() => setHeld(false)}
      className="toast-in pointer-events-auto flex w-[380px] max-w-full items-center gap-3.5 rounded-[14px] bg-[#26262a]/95 py-3 pr-3 pl-[18px] shadow-[inset_0_0_0_1px_rgb(255_255_255/.14),0_14px_34px_rgb(0_0_0/.6)]"
    >
      <div className="flex min-w-0 flex-1 flex-col gap-[3px]">
        <p className="text-[14px] leading-[17px] font-semibold text-fg">Intro skipped</p>
        <p className="text-[13px] leading-4 text-[#c9c9cf]">{skipped.cuts ? "Your cut is still here." : "Your video is still here."}</p>
      </div>
      <Button pill onClick={backToIntro} className="h-[34px] shrink-0 px-3.5 font-semibold!">
        Back to intro
      </Button>
    </div>
  );
}
