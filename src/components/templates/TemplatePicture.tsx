import { useTemplates } from "../../lib/templates";
import { FadeImg } from "../ui";

/**
 * What a template looks like, filling its box: a picture of the video it was made from, cropped to it, or for one from
 * another person the moments drawn from the template itself, whole, so nothing in a corner is lost.
 */
export function TemplatePicture({ id }: { id: string }) {
  const poster = useTemplates((s) => s.posters[id]);
  if (!poster?.urls.length) return null;
  // A title sits in the upper half of a tall picture, so the crop keeps more of it than of the bottom.
  if (!poster.drawn) return <FadeImg src={poster.urls[0]} alt="" draggable={false} className="h-full w-full object-cover object-[50%_30%]" />;
  return (
    <div className="flex h-full w-full justify-center gap-px">
      {poster.urls.map((url, i) => (
        <FadeImg key={i} src={url} alt="" draggable={false} className="h-full min-w-0 object-contain" />
      ))}
    </div>
  );
}
