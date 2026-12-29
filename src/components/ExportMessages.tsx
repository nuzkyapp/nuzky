import { useLayoutEffect, useRef, useState, type ReactNode } from "react";

export function LongText({ showsEnd = false, children }: { showsEnd?: boolean; children: ReactNode }) {
  const box = useRef<HTMLDivElement>(null);
  const [scrolls, setScrolls] = useState(false);
  useLayoutEffect(() => setScrolls(box.current!.scrollHeight > box.current!.clientHeight), [children]);
  return (
    <div ref={box} tabIndex={scrolls ? 0 : undefined} className={`flex max-h-[90px] min-w-0 overflow-y-auto ${showsEnd ? "flex-col-reverse" : "flex-col"}`}>
      <div>{children}</div>
    </div>
  );
}

export function ExportMessages({ more, children }: { more?: ReactNode; children: ReactNode }) {
  return (
    <div data-export-messages className="flex max-h-[40vh] shrink-0 flex-col gap-2.5 overflow-y-auto border-t border-white/[.07] px-5 py-3.5 [&:not(:has(>:not(:empty)))]:hidden">
      <div className="-m-1 flex min-h-0 flex-col gap-2.5 overflow-y-auto p-1 empty:hidden">{more}</div>
      {children}
    </div>
  );
}
