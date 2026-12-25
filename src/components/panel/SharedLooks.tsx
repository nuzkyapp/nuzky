import { useEffect, useRef, useState } from "react";
import { AlertCircle, ImageOff, WifiOff, X } from "lucide-react";
import type { EffectKind, PluginEffect } from "../../lib/effects";
import { galleryError, loadGallery, size, stopInstall, useGallery } from "../../lib/gallery";
import { addShared, browseShared, jumpToShared, loadPreview, previewKey, sharedLooks, useShared, type SharedLook } from "../../lib/sharedLooks";
import { reducedMotion } from "../../lib/tiles";
import { UpdateNuzkyButton } from "../Updates";
import { BeforeAfter, Button, IconButton, LockReason, ProgressBar, lockedProps, useLockReason } from "../ui";

const WORDS: Record<EffectKind, string> = { effect: "effects", color: "colour looks", transition: "transitions" };
const GRID = "grid grid-cols-[repeat(auto-fill,minmax(112px,1fr))] gap-x-2 gap-y-3";
/** As `PREVIEW` in crates/mcp/src/plugin_gallery.rs: a preview is frames of this shape, one under another. */
const FRAME = { width: 320, height: 180 };

function frame(url: string, frames: number, at: number) {
  return { backgroundImage: `url(${url})`, backgroundSize: `100% ${frames * 100}%`, backgroundPositionY: frames > 1 ? `${(at / (frames - 1)) * 100}%` : "0" };
}

/** The author's picture of a look: a colour split into before and after, the others still until pointed at. */
function Picture({ look, kind, playing }: { look: SharedLook; kind: EffectKind; playing: boolean }) {
  const box = useRef<HTMLSpanElement>(null);
  const url = useShared((s) => s.previews[previewKey(look)]);
  const [frames, setFrames] = useState(0);
  const latest = useRef(look);
  latest.current = look;
  const key = previewKey(look);
  // A picture that failed is asked for again only with a new list.
  const list = useGallery((s) => s.list);
  useEffect(() => {
    if (!box.current) return;
    const seen = new IntersectionObserver((entries) => entries.some((e) => e.isIntersecting) && loadPreview(latest.current), { rootMargin: "200px" });
    seen.observe(box.current);
    return () => seen.disconnect();
  }, [key, list]);
  useEffect(() => {
    if (!url) return;
    let live = true;
    const image = new Image();
    image.onload = () => live && setFrames(Math.max(1, Math.round((image.naturalHeight / image.naturalWidth) * (FRAME.width / FRAME.height))));
    image.src = url;
    return () => {
      live = false;
    };
  }, [url]);
  let shown;
  if (url === null || !look.preview)
    shown = (
      <span className="absolute inset-0 flex items-center justify-center bg-white/[.06] text-muted">
        <ImageOff size={16} />
      </span>
    );
  else if (!url || frames === 0) shown = <span className="skeleton absolute inset-0 opacity-60" />;
  else if (kind === "color" && frames === 2)
    shown = <BeforeAfter before={<span className="absolute inset-0" style={frame(url, 2, 0)} />} after={<span className="absolute inset-0" style={frame(url, 2, 1)} />} />;
  else
    shown = (
      <span
        className={`absolute inset-0 ${playing && frames > 1 ? "tile-play-down" : ""}`}
        style={{
          ...frame(url, frames, Math.floor(frames / 2)),
          ...(playing && { animationDuration: `${frames / (kind === "transition" ? 13 : 8)}s`, animationTimingFunction: `steps(${frames}, jump-none)` }),
        }}
      />
    );
  return (
    <span ref={box} className="relative block aspect-video w-full overflow-hidden rounded-[10px] border border-white/[.08] bg-bg group-enabled:group-hover:border-white/30" data-shared-preview={url ? "shown" : undefined}>
      {shown}
    </span>
  );
}

function Tile({ look, kind, blocked, onAdd }: { look: SharedLook; kind: EffectKind; blocked: string | null; onAdd: (look: SharedLook) => void }) {
  const lock = useLockReason();
  const installing = useGallery((s) => s.installing);
  const [playing, setPlaying] = useState(false);
  const { plugin: p } = look;
  const mine = installing?.id === p.id;
  const why = lock ?? blocked ?? (installing && !mine ? "Another one is being added" : null);
  const licence = p.license || "No licence given";
  const about = `by ${p.author || "an unnamed author"}, ${licence}, ${size(p.size)}`;
  const play = (on: boolean) => setPlaying(on && !reducedMotion.matches);
  return (
    <div className="relative min-w-0" data-shared-look={`${p.id}/${look.id}`}>
      <button
        type="button"
        aria-label={`Add ${look.name} ${about}`}
        aria-busy={mine || undefined}
        title={why ?? `Add ${look.name} ${about}${p.description ? `. ${p.description}` : ""}`}
        {...lockedProps(why)}
        onClick={why || mine ? undefined : () => onAdd(look)}
        onPointerEnter={() => play(true)}
        onPointerLeave={() => play(false)}
        onFocus={(e) => e.currentTarget.matches(":focus-visible") && play(true)}
        onBlur={() => play(false)}
        className="group flex w-full min-w-0 flex-col gap-1.5 rounded-[10px] text-left aria-disabled:cursor-not-allowed aria-disabled:opacity-40"
      >
        <Picture look={look} kind={kind} playing={playing && !why} />
        <span className="flex w-full min-w-0 flex-col text-[11px] leading-[15px] text-muted">
          <span className="truncate text-fg">{look.name}</span>
          <span className="flex justify-between gap-1.5">
            <span className="truncate">{p.author}</span>
            <span className="tabular shrink-0">{size(p.size)}</span>
          </span>
          <span className="truncate">{licence}</span>
        </span>
      </button>
      {mine && (
        <span className="absolute inset-x-0 top-0 flex aspect-video flex-col justify-between rounded-[10px] bg-black/60 p-1.5">
          <LockReason.Provider value={null}>
            <IconButton label={`Stop adding ${look.name}`} className="size-6 self-end" onClick={stopInstall}>
              <X size={14} />
            </IconButton>
          </LockReason.Provider>
          <ProgressBar value={installing.percent / 100} label={`Adding ${look.name}`} />
        </span>
      )}
    </div>
  );
}

function Problem({ text, install, retry }: { text: string; install: boolean; retry: () => void }) {
  const { title, detail, retry: again } = galleryError(text, install);
  const Icon = text.startsWith("OFFLINE") ? WifiOff : AlertCircle;
  return (
    <div role="alert" className="flex flex-col items-start gap-2 text-[12px] text-muted">
      <p className="flex items-start gap-1.5">
        <Icon size={14} className="mt-px shrink-0 text-warn" />
        <span className="select-text">
          <span className="text-fg">{title}.</span> {detail}
        </span>
      </p>
      {again && (
        <Button className="h-7 text-[12px]" onClick={retry}>
          Try again
        </Button>
      )}
      {text.startsWith("GALLERY_NEWER") && <UpdateNuzkyButton className="h-7 px-3 text-[12px]" />}
    </div>
  );
}

/** At the top of a tab, as the gallery itself comes after everything the tab already has. */
export function GalleryLink() {
  return (
    <LockReason.Provider value={null}>
      <Button variant="ghost" className="-mr-1 h-6 shrink-0 px-1 text-[12px] text-accent! hover:text-accent!" onClick={jumpToShared} title="Looks other people shared, read from GitHub">
        Browse gallery
      </Button>
    </LockReason.Provider>
  );
}

/**
 * The gallery's looks of one kind that are not installed, under the tab's own. Nothing is read until the user asks,
 * and a click adds one and puts it on what the tab names, unless `blocked` says why it cannot.
 */
export function SharedLooks({ kind, blocked, onAdd }: { kind: EffectKind; blocked: string | null; onAdd: (effect: PluginEffect) => void }) {
  const browsing = useShared((s) => s.browsing);
  const list = useGallery((s) => s.list);
  const error = useGallery((s) => s.error);
  const failed = useGallery((s) => s.failed);
  const section = useRef<HTMLElement>(null);
  const [tried, setTried] = useState<SharedLook | null>(null);
  const looks = sharedLooks(list ?? [], kind);
  const jump = useShared((s) => s.jump);
  const loaded = !!list || !!error;
  useEffect(() => {
    if (!jump) return;
    section.current?.scrollIntoView({ block: "start", behavior: reducedMotion.matches ? "auto" : "smooth" });
    if (loaded) useShared.setState({ jump: false });
  }, [jump, loaded]);
  const add = (look: SharedLook) => {
    setTried(look);
    const keyboard = !!section.current?.querySelector("[data-shared-look] button:focus-visible");
    void addShared(look, (effect) => {
      onAdd(effect);
      requestAnimationFrame(() => document.querySelector(`[data-look="${CSS.escape(`${effect.plugin}/${effect.id}`)}"]`)?.scrollIntoView({ block: "nearest" }));
      // Its tile leaves the gallery, so the keyboard goes on from the next one.
      if (keyboard) requestAnimationFrame(() => section.current?.querySelector<HTMLElement>("[data-shared-look] button")?.focus());
    });
  };
  let body;
  if (!browsing)
    body = (
      <LockReason.Provider value={null}>
        <Button className="w-full" onClick={browseShared} title="Reads the list from GitHub">
          Browse {WORDS[kind]}
        </Button>
      </LockReason.Provider>
    );
  else if (error) body = <Problem text={error} install={false} retry={() => void loadGallery()} />;
  else if (!list)
    body = (
      <div role="status" aria-label="Loading the gallery" className={GRID}>
        {[0, 1, 2, 3].map((i) => (
          <div key={i} className="flex flex-col gap-1.5">
            <div className="skeleton aspect-video rounded-[10px]" />
            <div className="skeleton h-3 w-2/3 rounded" />
          </div>
        ))}
      </div>
    );
  else if (looks.length === 0) {
    const had = list.some((p) => p.looks.some((l) => l.kind === kind) && ["installed", "update", "changed"].includes(p.state));
    body = <p className="text-[12px] text-muted">{had ? `You have all the ${WORDS[kind]} of the gallery.` : `The gallery has no ${WORDS[kind]} yet.`}</p>;
  } else
    body = (
      <div className={GRID}>
        {looks.map((look) => (
          <Tile key={`${look.plugin.id}/${look.id}`} look={look} kind={kind} blocked={blocked} onAdd={add} />
        ))}
      </div>
    );
  const mine = failed && tried && failed.id === tried.plugin.id ? failed : null;
  return (
    <section ref={section} className="flex flex-col gap-2" aria-label="From the gallery" data-shared={kind}>
      <h3 className="flex min-h-6 items-center text-[13px] font-semibold text-fg">From the gallery</h3>
      {body}
      {mine && tried && <Problem text={mine.text} install retry={() => add(tried)} />}
    </section>
  );
}
