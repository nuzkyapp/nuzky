import { listen } from "@tauri-apps/api/event";
import { Check, Ellipsis, Plus } from "lucide-react";
import { type ReactNode, useEffect, useRef, useState } from "react";
import { create } from "zustand";
import { api, errorText, plainError } from "../../lib/api";
import { CAPTION_STYLES, scaleStyle } from "../../lib/presets";
import { captionLimits, useSpeech, type CaptionLook } from "../../lib/speech";
import { previewHandlers, useEditor, type EditInput } from "../../lib/store";
import type { CaptionPreset, Clip, EditCmd, Project } from "../../lib/types";
import { frameIn, reducedMotion, useCanvasRatio, type TileSource } from "../../lib/tiles";
import { TRANSLATION_SIZE } from "../panel/CaptionLanguages";
import { Button, IconButton, Menu, PictureGrid, TilePicture, lockedProps, useLockReason } from "../ui";

/** The built-in styles for a captions track: a translation has no spoken words, so none of the styles that light or colour them. */
export const builtInStyles = (translation: boolean) => (translation ? CAPTION_STYLES.filter((s) => !s.style.highlight && !s.style.keywords) : CAPTION_STYLES);

/**
 * `preset` as it goes on a captions track: a translation's stays smaller than the speech over it and has no highlight or
 * key words; a style of the user's own (`own`) keeps its size, saved as it was.
 */
export function forTrack(preset: CaptionPreset, translation: boolean, own: boolean): CaptionPreset {
  if (!translation) return preset;
  return { ...preset, style: { ...(own ? preset.style : scaleStyle(preset.style, TRANSLATION_SIZE)), highlight: null, keywords: null } };
}

/** The playhead while paused; playing keeps the moment it started from, so tiles are not drawn again every frame. */
export function usePausedPlayhead(): number {
  const at = useEditor((s) => (s.playing ? null : s.timeUs));
  const last = useRef(0);
  if (at !== null) last.current = at;
  return last.current;
}

/** How long a caption style tile plays at most from the caption it shows: that caption and the next ones. */
const PLAYS_US = 3_000_000;

/**
 * What a style's tile shows before there are captions: the captions Generate would make in the look, over the clips
 * `clipIds` or the whole video, at the playhead, over the video there, or over the sample video and its words without
 * a video or a transcript.
 */
export function useGenerateSource(clipIds: string[] | null): (look: CaptionLook) => TileSource {
  const epoch = useEditor((s) => s.snap?.sessionEpoch);
  const revision = useEditor((s) => s.snap?.revision);
  const stored = useSpeech((s) => s.stored);
  const words = useSpeech((s) => s.captionWords);
  const atUs = usePausedPlayhead();
  const { maxWords, maxChars } = captionLimits(words);
  return (look) => ({
    key: `generate ${epoch} ${revision} ${stored} ${atUs} ${maxWords} ${clipIds?.join(" ")} ${JSON.stringify(look)}`,
    scene: () => ({ type: "captions", look, atUs, maxWords, maxChars, clipIds }),
  });
}

/**
 * What a style's tile shows for captions on the timeline: `clip` as `cmds` leave it, at the playhead when it is on the
 * clip, else where its second word is said, past the style's entry and before its exit; it plays from the clip's start.
 * `cmds` builds the edits from the project for the time the tile plays, which they need not reach beyond.
 */
export function useRestyleSource(clip: Clip): (look: CaptionLook, scope: string, cmds: (project: Project, from: number, until: number) => EditCmd[] | null) => TileSource {
  const epoch = useEditor((s) => s.snap?.sessionEpoch);
  const revision = useEditor((s) => s.snap?.revision);
  const fps = useEditor((s) => s.snap?.project.canvas.fps || 30);
  const frameUs = 1e6 / fps;
  const playhead = usePausedPlayhead();
  const end = clip.startUs + clip.durationUs;
  const on = playhead >= clip.startUs && playhead < end;
  const words = clip.content.type === "text" ? (clip.content.words ?? []) : [];
  const said = words[1] ?? words[0];
  const fromUs = clip.startUs;
  const untilUs = clip.startUs + Math.max(clip.durationUs, PLAYS_US);
  return (look, scope, cmds) => {
    const low = clip.startUs + (look.animIn?.durationUs ?? 0);
    const high = end - (look.animOut?.durationUs ?? 0) - Math.ceil(frameUs);
    const base = on ? playhead : said ? clip.startUs + (said.startUs + said.endUs) / 2 : clip.startUs + clip.durationUs / 2;
    const atUs = frameIn(low > high ? clip.startUs + clip.durationUs / 2 : Math.min(Math.max(base, low), high), clip.startUs, end, fps);
    return {
      key: `restyle ${epoch} ${revision} ${clip.id} ${scope} ${atUs} ${JSON.stringify(look)}`,
      scene: () => {
        const project = useEditor.getState().snap?.project;
        return { type: "edits", cmds: (project && cmds(project, fromUs, untilUs)) ?? [], atUs, fromUs, untilUs };
      },
    };
  };
}

/** The user's own caption styles, one list for the Captions tab and every caption's inspector. */
const useOwnStyles = create<{ styles: CaptionPreset[]; error: string | null }>(() => ({ styles: [], error: null }));

const loadOwnStyles = () =>
  api.captionStyles().then(
    (styles) => useOwnStyles.setState({ styles, error: null }),
    (e) => useOwnStyles.setState({ error: plainError(errorText(e)) }),
  );

/**
 * The user's own caption styles, read again each time a place showing them opens, as an agent may have saved one
 * meanwhile, and when they synced from another computer.
 */
export function useMyStyles() {
  const styles = useOwnStyles((s) => s.styles);
  const error = useOwnStyles((s) => s.error);
  useEffect(() => {
    void loadOwnStyles();
    const off = listen("caption-styles-changed", () => void loadOwnStyles());
    return () => void off.then((unlisten) => unlisten());
  }, []);
  /** Runs a change and shows the list it returns; resolves to why it failed, or null. */
  const change = async (run: () => Promise<CaptionPreset[]>) => {
    try {
      useOwnStyles.setState({ styles: await run(), error: null });
      return null;
    } catch (e) {
      return plainError(errorText(e));
    }
  };
  return { styles, error, change };
}

/** A tile of the user's own style: its menu (…, right click, the context menu key), F2 to rename and a ref for focus. */
export type OwnTile = { menu: (at: { x: number; y: number }, keyboard: boolean) => void; rename: () => void; ref: (el: HTMLButtonElement | null) => void };

export type Tile = (preset: CaptionPreset, own?: OwnTile) => ReactNode;

/**
 * A caption style tile: a frame the engine draws of captions in the style, over the user's video in the canvas's shape,
 * playing its frames while pointed at or focused, over the style's name; checked while the captions have the look.
 */
export function StyleTile({
  preset,
  source,
  current,
  disabled,
  title,
  onApply,
  preview,
  own,
}: {
  preset: CaptionPreset;
  /** What the tile's picture shows: what clicking it would leave, or Generate would make. */
  source: TileSource | null;
  current: boolean;
  disabled: boolean;
  title: string;
  onApply: () => void;
  /** The change the preview draws while the tile is pointed at or focused, before a click applies it. */
  preview?: EditInput | null;
  own?: OwnTile;
}) {
  const lock = useLockReason();
  const [playing, setPlaying] = useState(false);
  // The user's own styles are not the project: recognition running leaves renaming and deleting them alone.
  const openMenu = (at: { x: number; y: number }, keyboard: boolean) => !lock && own?.menu(at, keyboard);
  const drawn = previewHandlers(disabled ? null : preview);
  const play = (on: boolean) => setPlaying(on && !reducedMotion.matches);
  return (
    <div className="group relative min-w-0">
      <button
        type="button"
        ref={own?.ref}
        data-style-tile
        aria-pressed={current}
        aria-disabled={disabled || undefined}
        title={title}
        onClick={disabled ? undefined : onApply}
        onClickCapture={drawn.onClickCapture}
        onPointerEnter={() => {
          play(true);
          drawn.onPointerEnter?.();
        }}
        onPointerLeave={() => {
          play(false);
          drawn.onPointerLeave();
        }}
        onFocus={(e) => {
          if (e.currentTarget.matches(":focus-visible")) play(true);
          drawn.onFocus?.();
        }}
        onBlur={() => {
          play(false);
          drawn.onBlur();
        }}
        onContextMenu={(e) => {
          if (!own) return;
          e.preventDefault();
          openMenu({ x: e.clientX, y: e.clientY }, false);
        }}
        onKeyDown={(e) => {
          if (!own || lock) return;
          if (e.key === "F2") {
            e.preventDefault();
            own.rename();
          } else if (e.key === "ContextMenu" || (e.shiftKey && e.key === "F10")) {
            e.preventDefault();
            const r = e.currentTarget.getBoundingClientRect();
            openMenu({ x: r.left, y: r.bottom + 4 }, true);
          }
        }}
        className="flex w-full min-w-0 flex-col gap-1.5 rounded-[10px] text-left aria-disabled:cursor-not-allowed"
      >
        <span
          className={`relative block w-full overflow-hidden rounded-[10px] border transition-colors duration-[120ms] ease-out ${
            current ? "border-accent shadow-[0_0_0_1px_var(--color-accent)]" : disabled ? "border-white/[.08]" : "border-white/[.08] group-hover:border-white/30"
          }`}
        >
          <TilePicture source={source} playing={playing && !disabled} className={disabled ? "opacity-40" : ""} />
          {current && (
            <span aria-hidden className="absolute top-1 right-1 flex h-3.5 w-3.5 items-center justify-center rounded-full bg-accent-strong text-white shadow-[0_1px_2px_rgb(0_0_0/.5)]">
              <Check size={10} strokeWidth={3} />
            </span>
          )}
        </span>
        <span className={`w-full truncate text-center text-[11px] ${current ? "font-medium text-fg" : "text-muted"} ${disabled ? "opacity-40" : ""}`}>{preset.name}</span>
      </button>
      {own && !lock && (
        <button
          type="button"
          tabIndex={-1}
          aria-hidden
          title="More"
          onClick={(e) => {
            const r = e.currentTarget.getBoundingClientRect();
            openMenu({ x: r.left, y: r.bottom + 4 }, false);
          }}
          className="absolute top-6 right-1 flex h-5 w-5 items-center justify-center rounded-full bg-black/55 text-fg opacity-0 transition-opacity duration-[120ms] group-hover:opacity-100 hover:bg-black/75"
        >
          <Ellipsis size={12} />
        </button>
      )}
    </div>
  );
}

/** The user's own styles: save the current look under a name, apply, rename and delete. */
export function MyStyles({ look, mine, tile }: { look: CaptionLook; mine: ReturnType<typeof useMyStyles>; tile: Tile }) {
  const lock = useLockReason();
  const ratio = useCanvasRatio();
  const [naming, setNaming] = useState<{ from: string | null; error?: string } | null>(null);
  const [menu, setMenu] = useState<{ name: string; at: { x: number; y: number }; keyboard: boolean } | null>(null);
  const add = useRef<HTMLButtonElement>(null);
  const tiles = useRef(new Map<string, HTMLButtonElement>());
  const [focus, setFocus] = useState<{ name: string | null } | null>(null);
  useEffect(() => {
    if (!focus) return;
    ((focus.name && tiles.current.get(focus.name)) || add.current)?.focus();
    setFocus(null);
  }, [focus]);
  const unique = (base: string) => {
    for (let n = 1; ; n++) if (!mine.styles.some((s) => s.name.toLowerCase() === `${base} ${n}`.toLowerCase())) return `${base} ${n}`;
  };
  const done = (name: string | null) => {
    setNaming(null);
    setFocus({ name });
  };
  const save = async (name: string) => {
    const from = naming?.from ?? null;
    if (lock || from === name) return done(from);
    const error = from ? await mine.change(() => api.renameCaptionStyle(from, name)) : await mine.change(() => api.saveCaptionStyle({ name, style: look.style, animIn: look.animIn, animOut: look.animOut }));
    if (error) setNaming({ from, error });
    else done(name);
  };
  const remove = async (name: string) => {
    const at = mine.styles.findIndex((s) => s.name === name);
    const style = mine.styles[at];
    if (!style) return;
    const error = await mine.change(() => api.deleteCaptionStyle(name));
    if (error) return useEditor.getState().toast({ kind: "error", text: error });
    const rest = mine.styles.filter((s) => s.name !== name);
    setFocus({ name: (rest[at] ?? rest[at - 1])?.name ?? null });
    useEditor.getState().toast({ kind: "info", text: `Deleted “${name}”`, action: { label: "Undo", run: () => void undo(style) } });
  };
  const undo = async (style: CaptionPreset) => {
    const error = await mine.change(() => api.saveCaptionStyle(style));
    if (error) useEditor.getState().toast({ kind: "error", text: error });
  };

  return (
    <div className="flex flex-col gap-1.5">
      <div className="flex min-h-6 items-center justify-between gap-2">
        <span className="text-[12px] text-muted">My styles</span>
        <IconButton ref={add} label="Save the current look as a style" disabled={!!naming} onClick={() => setNaming({ from: null })} className="h-6 w-6">
          <Plus size={14} />
        </IconButton>
      </div>
      {naming && <NameField key={naming.from ?? ""} initial={naming.from ?? unique("My style")} error={naming.error} onSave={save} onCancel={() => done(naming.from)} />}
      {mine.error && <p className="text-[12px] text-danger">{mine.error}</p>}
      {mine.styles.length > 0 ? (
        <PictureGrid>
          {mine.styles.map((s) =>
            tile(s, {
              menu: (at, keyboard) => setMenu({ name: s.name, at, keyboard }),
              rename: () => setNaming({ from: s.name }),
              ref: (el) => void (el ? tiles.current.set(s.name, el) : tiles.current.delete(s.name)),
            }),
          )}
        </PictureGrid>
      ) : (
        !naming &&
        !mine.error && (
          <PictureGrid>
            <button
              type="button"
              {...lockedProps(lock)}
              onClick={lock ? undefined : () => setNaming({ from: null })}
              style={{ aspectRatio: ratio }}
              className="flex min-w-0 items-center justify-center gap-1 whitespace-nowrap rounded-[10px] border border-dashed border-white/[.15] text-[11px] text-muted transition-colors duration-[120ms] hover:border-white/30 hover:text-fg aria-disabled:cursor-not-allowed aria-disabled:opacity-40"
            >
              <Plus size={12} /> Save look
            </button>
          </PictureGrid>
        )
      )}
      {menu && (
        <Menu
          label={`${menu.name} style`}
          at={menu.at}
          keyboard={menu.keyboard}
          onClose={(chose) => {
            if (!chose) setFocus({ name: menu.name });
            setMenu(null);
          }}
          items={[
            { label: "Rename", shortcut: "F2", run: () => setNaming({ from: menu.name }) },
            { label: "Delete", danger: true, run: () => void remove(menu.name) },
          ]}
        />
      )}
    </div>
  );
}

export function NameField({ label = "Style name", initial, error, onSave, onCancel }: { label?: string; initial: string; error?: string; onSave: (name: string) => void; onCancel: () => void }) {
  const [name, setName] = useState(initial);
  const ref = useRef<HTMLInputElement>(null);
  useEffect(() => ref.current?.select(), []);
  useEffect(() => {
    if (error) ref.current?.focus();
  }, [error]);
  const submit = () => (name.trim() ? onSave(name.trim()) : onCancel());
  return (
    <div className="flex flex-col gap-1">
      <div className="flex items-center gap-1.5">
        <input
          ref={ref}
          aria-label={label}
          aria-invalid={!!error || undefined}
          value={name}
          maxLength={40}
          onChange={(e) => setName(e.target.value)}
          onKeyDown={(e) => {
            e.stopPropagation();
            if (e.key === "Enter") submit();
            else if (e.key === "Escape") onCancel();
          }}
          className={`h-8 min-w-0 flex-1 rounded-lg border bg-white/[.055] px-2.5 text-[13px] text-fg outline-none ${error ? "border-danger" : "border-white/[.08] focus:border-accent"}`}
        />
        <Button onClick={submit}>Save</Button>
        <Button variant="ghost" onClick={onCancel}>
          Cancel
        </Button>
      </div>
      {error && <p className="text-[12px] text-danger">{error}</p>}
    </div>
  );
}
