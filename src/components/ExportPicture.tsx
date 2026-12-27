import { useEffect, useState, type ReactNode } from "react";

/** The whole frame an export shows of its video, `waiting` until it is drawn. */
export function ExportPicture({ image, waiting }: { image: Promise<string | null> | undefined; waiting: ReactNode }) {
  const [drawn, setDrawn] = useState<{ image: Promise<string | null>; url: string | null } | null>(null);
  useEffect(() => {
    let current = true;
    void image?.then((url) => current && setDrawn({ image, url }));
    return () => {
      current = false;
    };
  }, [image]);
  return drawn?.url && drawn.image === image ? <img src={drawn.url} alt="" className="h-full w-full object-contain" /> : waiting;
}
