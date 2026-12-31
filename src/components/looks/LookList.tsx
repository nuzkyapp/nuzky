import { useEffect, useRef, type KeyboardEvent } from "react";
import { closeLooks, showLook, stepLook, takeLook, useLooks } from "../../lib/compareLooks";
import { useEditor } from "../../lib/store";
import { Button, FadeImg, LockReason } from "../ui";

/** The versions the agents made, in the timeline's place: one tab stop, whose arrows switch the preview at the same moment. */
export function LookList({ height }: { height: number }) {
  const { looks, stills, using } = useLooks();
  const canvas = useEditor((s) => s.snap?.project.canvas);
  // In the video's shape, as tall as the pane leaves room for, or as wide as the words beside it do.
  const ratio = canvas ? canvas.width / canvas.height : 9 / 16;
  const frame = ratio < 1 ? { height: 120, width: 120 * ratio } : { width: 112, height: 112 / ratio };
  const current = useEditor((s) => s.comparing?.version);
  const list = useRef<HTMLDivElement>(null);
  const shown = looks.find((l) => l.version === current);
  // Switched from the keyboard anywhere, the card shown keeps the focus and stays in view.
  useEffect(() => {
    const card = list.current?.querySelector<HTMLElement>(`[data-look="${current}"]`);
    card?.scrollIntoView({ block: "nearest", inline: "nearest" });
    if (list.current?.contains(document.activeElement) || document.activeElement === document.body) card?.focus();
  }, [current]);
  const onKey = (e: KeyboardEvent) => {
    const to = { Home: -looks.length, End: looks.length }[e.key];
    if (e.key === "Enter") void takeLook();
    else if (to !== undefined) stepLook(to);
    else return;
    e.preventDefault();
    e.stopPropagation();
  };
  return (
    <LockReason.Provider value={null}>
      <section className="pane flex flex-col overflow-hidden" style={{ height }} aria-label="Versions">
        <div className="flex h-11 shrink-0 items-center gap-2 pl-3.5 pr-2.5">
          <h2 className="min-w-0 flex-1 truncate text-[13px] font-semibold text-fg">
            {looks.length === 1 ? "1 version" : `${looks.length} versions`}
            {looks.length > 1 && <span className="font-normal text-muted"> · ← → switch and stay at the same moment</span>}
          </h2>
          <Button variant="ghost" className="h-7 px-2.5 text-[12px]" title="Close without using a version (Esc). They stay in the chat." onClick={closeLooks}>
            Keep the project as it is
          </Button>
          <Button variant="primary" pill disabled={using || !shown} title="Put this version in the project. The others stay in the chat." onClick={() => void takeLook()} className="max-w-[240px]">
            <span className="truncate">Use {shown?.name ?? "this version"}</span>
          </Button>
        </div>
        <div ref={list} role="listbox" aria-label="Versions" onKeyDown={onKey} className="grid min-h-0 flex-1 auto-cols-[minmax(204px,1fr)] [@media(max-height:820px)]:auto-cols-[minmax(176px,1fr)] grid-flow-col items-start gap-2 overflow-x-auto p-2.5 pt-1">
          {looks.map((look) => {
            const chosen = look.version === current;
            return (
              <div
                key={look.version}
                role="option"
                aria-selected={chosen}
                data-look={look.version}
                tabIndex={chosen ? 0 : -1}
                onClick={() => void showLook(look.version)}
                className={`flex cursor-pointer gap-3 rounded-xl p-2.5 transition-colors duration-[120ms] ease-out focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent ${
                  chosen ? "bg-raised shadow-[inset_0_0_0_2px_var(--color-accent)]" : "bg-white/[.055] shadow-[inset_0_0_0_1px_rgb(255_255_255/.06)] hover:shadow-[inset_0_0_0_1px_rgb(255_255_255/.16)]"
                }`}
              >
                <span className="flex shrink-0 items-center justify-center bg-stage" style={frame}>
                  {stills[look.version] ? (
                    <FadeImg src={stills[look.version]!} alt="" className="h-full w-full" />
                  ) : (
                    stills[look.version] === undefined && <span className="skeleton h-full w-full opacity-60" />
                  )}
                </span>
                <span className="flex min-w-0 flex-1 flex-col gap-1 pt-0.5">
                  <span className="truncate text-[13px] font-semibold text-fg" title={look.name}>
                    {look.name}
                  </span>
                  <span className="line-clamp-4 text-[12px] leading-[17px] text-muted">{look.about}</span>
                  {!look.finished && <span className="text-[12px] leading-[17px] text-fg/85">Not finished</span>}
                </span>
              </div>
            );
          })}
        </div>
      </section>
    </LockReason.Provider>
  );
}
