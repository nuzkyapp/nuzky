import { createContext, useContext, useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { AlertCircle, ChevronLeft, ChevronRight, Film, Image as ImageIcon, Loader2, X } from "lucide-react";
import { attachmentPicture, detach, useAgent, type Attachment } from "../../lib/agent";
import { formatLength } from "../../lib/time";
import { IconButton } from "../ui";

/** The most pictures a sent message shows in its one row; with more, the last place says how many more there are. */
const SENT_MOST = 6;
/** Under this height over the field, the larger picture covers the field too. */
const LOOK_ROOM = 240;

interface Look {
  list: Attachment[];
  at: number;
  /** The picture it was opened from, which takes the focus back. */
  from: HTMLElement;
  /** From the draft, where `Delete` takes it off. */
  draft: boolean;
  /** Each opening takes the keyboard, and stepping through leaves it where it is. */
  opened: number;
  bottom: number;
}

const Looks = createContext<{ look: Look | null; show: (list: Attachment[], at: number, from: HTMLElement) => void; close: () => void }>({ look: null, show: () => {}, close: () => {} });

/** Takes an attachment off the draft; the keyboard goes to the one beside it, or to the field after the last. */
function takeOff(tile: HTMLElement, path: string) {
  const place = tile.parentElement!;
  const beside = (place.nextElementSibling ?? place.previousElementSibling)?.querySelector<HTMLElement>("[data-attachment]");
  (beside ?? tile.closest("[data-spot=ai-field]")?.querySelector("textarea"))?.focus();
  detach(path);
}

const deletes = (e: KeyboardEvent) => e.key === "Delete" || e.key === "Backspace";

/** Keeps Delete among the attachments from the editor, which would take the selected clips. */
function keepDelete(e: KeyboardEvent) {
  if (!deletes(e)) return;
  e.preventDefault();
  e.stopPropagation();
}

const kindName = (a: Attachment) => (a.kind === "video" ? "Video" : "Picture");

/** The conversation and the field, over which a click on an attachment shows it larger. */
export function AttachmentLooks({ children }: { children: ReactNode }) {
  const box = useRef<HTMLDivElement>(null);
  const [look, setLook] = useState<Look | null>(null);
  const close = () => setLook(null);
  const draft = useAgent((s) => s.attachments);
  const adding = useAgent((s) => s.attaching > 0 || s.fileDrop !== null);
  const chat = useAgent((s) => s.chat);
  // It shows a list as it was when opened, over a field of that height.
  useEffect(close, [draft, adding, chat]);
  const show = (list: Attachment[], at: number, from: HTMLElement) => {
    const area = box.current!.getBoundingClientRect();
    const field = box.current!.querySelector("[data-spot=ai-field]")?.getBoundingClientRect();
    const over = field ? area.bottom - field.top : 0;
    setLook({ list, at, from, draft: list === draft, opened: performance.now(), bottom: area.height - over < LOOK_ROOM ? 8 : over + 8 });
  };
  return (
    <Looks.Provider value={{ look, show, close }}>
      <div ref={box} className="relative flex min-h-0 flex-1 flex-col">
        {children}
        {look && <LargerLook look={look} go={(at) => setLook({ ...look, at })} close={close} />}
      </div>
    </Looks.Provider>
  );
}

function LargerLook({ look, go, close }: { look: Look; go: (at: number) => void; close: () => void }) {
  const card = useRef<HTMLDivElement>(null);
  const { list, at, from } = look;
  const shown = list[at];
  const step = (by: number) => go((at + by + list.length) % list.length);
  useEffect(() => card.current?.focus(), [look.opened]);
  const back = useRef(from);
  useLayoutEffect(() => void (back.current = from), [from]);
  // However it closes, the keyboard goes back to the picture: left on the page, Delete would take the selected clips.
  useLayoutEffect(() => {
    const el = card.current!;
    return () => {
      if (el.contains(document.activeElement)) back.current.focus();
    };
  }, []);
  useEffect(() => {
    const down = (e: PointerEvent) => {
      const target = e.target as Element;
      if (!card.current?.contains(target) && !target.closest("[data-attachment]")) close();
    };
    window.addEventListener("pointerdown", down, true);
    return () => window.removeEventListener("pointerdown", down, true);
  });
  const onKey = (e: KeyboardEvent<HTMLDivElement>) => {
    const own = e.target === e.currentTarget;
    if (deletes(e)) {
      if (look.draft) takeOff(from.parentElement!.parentElement!.children[at].querySelector("button")!, shown.path);
    } else if (e.key === "Escape" || (e.key === " " && own)) close();
    else if (e.key === "ArrowLeft" && list.length > 1) step(-1);
    else if (e.key === "ArrowRight" && list.length > 1) step(1);
    else return;
    // The editor's own arrows, Space and Delete rest while it is open.
    e.preventDefault();
    e.stopPropagation();
  };
  return (
    <div
      ref={card}
      role="group"
      aria-label={`${kindName(shown)} ${shown.name}`}
      data-testid="attachment-look"
      tabIndex={-1}
      onKeyDown={onKey}
      style={{ bottom: look.bottom, maxHeight: `calc(100% - ${look.bottom + 8}px)` }}
      className="overlay overlay-solid absolute inset-x-3 z-10 flex flex-col rounded-xl p-1.5 outline-none"
    >
      <LargerPicture key={shown.path} of={shown} />
      <div className="flex shrink-0 items-center gap-1.5 pt-1.5 pl-1.5 text-[12px]">
        <span className="min-w-0 flex-1 truncate font-medium text-secondary" title={shown.name}>
          {shown.name}
        </span>
        {shown.kind === "video" && (
          <span className="tabular flex shrink-0 items-center gap-1 text-tertiary" title="Video, shown as a still">
            <Film size={12} />
            {shown.durationUs ? formatLength(shown.durationUs) : null}
          </span>
        )}
        {list.length > 1 && (
          <span className="flex shrink-0 items-center">
            <IconButton label="Previous (←)" onClick={() => step(-1)} className="h-7 w-7" quiet>
              <ChevronLeft size={15} />
            </IconButton>
            <span className="tabular text-tertiary" role="status">
              <span className="sr-only">{shown.name}, </span>
              {at + 1} of {list.length}
            </span>
            <IconButton label="Next (→)" onClick={() => step(1)} className="h-7 w-7" quiet>
              <ChevronRight size={15} />
            </IconButton>
          </span>
        )}
        <IconButton label="Close (Esc)" onClick={close} className="h-7 w-7" quiet>
          <X size={15} />
        </IconButton>
      </div>
    </div>
  );
}

/** The small picture at once, and the file's own in its place once it is read. */
function LargerPicture({ of }: { of: Attachment }) {
  const [large, setLarge] = useState<string | null>(null);
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    let mounted = true;
    attachmentPicture(of.path).then(
      (url) => mounted && setLarge(url),
      () => mounted && setFailed(true),
    );
    return () => void (mounted = false);
  }, [of.path]);
  const picture = large ?? of.preview;
  return (
    <>
      {picture ? (
        <img src={picture} alt="" draggable={false} className="max-h-[320px] min-h-0 w-full rounded-lg bg-stage object-contain" />
      ) : (
        <span className="flex h-40 items-center justify-center rounded-lg bg-stage text-muted">{failed ? <ImageIcon size={20} /> : <Loader2 size={18} className="animate-spin" />}</span>
      )}
      {failed && (
        <p role="status" className="flex shrink-0 items-center gap-1.5 px-1.5 pt-1.5 text-[12px] text-secondary">
          <AlertCircle size={13} className="shrink-0 text-danger" />
          The file can't be read any more.
        </p>
      )}
    </>
  );
}

function Tile({ list, at, removable = false }: { list: Attachment[]; at: number; removable?: boolean }) {
  const { look, show, close } = useContext(Looks);
  const tile = useRef<HTMLButtonElement>(null);
  const a = list[at];
  const open = look?.list === list && look.at === at;
  // Going through them with the arrows keeps the shown one in sight.
  useEffect(() => {
    if (open && removable) tile.current?.scrollIntoView({ block: "nearest", inline: "nearest" });
  }, [open, removable]);
  const length = a.kind === "video" && a.durationUs ? formatLength(a.durationUs) : null;
  return (
    <span
      onKeyDown={(e) => {
        if (removable && deletes(e)) takeOff(tile.current!, a.path);
      }}
      className="group/tile relative h-10 w-10 shrink-0"
    >
      <button
        ref={tile}
        type="button"
        data-attachment
        aria-label={`${kindName(a)} ${a.name}`}
        aria-expanded={open}
        title={a.name}
        onClick={(e) => {
          e.stopPropagation();
          if (open) close();
          else show(list, at, e.currentTarget);
        }}
        className="relative block h-full w-full overflow-hidden rounded-[7px] bg-raised active:brightness-75"
      >
        {a.preview ? (
          <img src={a.preview} alt="" draggable={false} className="h-full w-full object-cover" />
        ) : (
          <span className="flex h-full items-center justify-center text-muted">{a.kind === "video" ? <Film size={15} /> : <ImageIcon size={15} />}</span>
        )}
        <span className={`absolute inset-0 rounded-[7px] ${open ? "border-2 border-accent" : "border border-white/10 group-hover/tile:border-white/40"}`} />
        {a.kind === "video" && a.preview && (
          <span className="tabular absolute bottom-[3px] left-[3px] flex h-[14px] items-center rounded bg-black/70 px-[3px] text-[11px] leading-none font-medium text-white">
            {length && length.length <= 5 ? length : <Film size={10} />}
          </span>
        )}
      </button>
      {removable && (
        <button
          type="button"
          aria-label={`Don't send ${a.name}`}
          title={`Don't send ${a.name}`}
          onClick={() => detach(a.path)}
          className="absolute top-0 right-0 flex h-5 w-5 items-center justify-center rounded-full bg-black/80 text-white opacity-0 group-focus-within/tile:opacity-100 group-hover/tile:opacity-100 [@media(hover:none)]:opacity-100"
        >
          <X size={11} />
        </button>
      )}
    </span>
  );
}

/** What is attached to the draft: one row of small pictures that scrolls sideways. */
export function DraftAttachments({ attachments, adding }: { attachments: Attachment[]; adding: number }) {
  const row = useRef<HTMLDivElement>(null);
  const count = attachments.length + adding;
  const before = useRef(0);
  // What was just added comes into view.
  useLayoutEffect(() => {
    if (count > before.current && row.current) row.current.scrollLeft = row.current.scrollWidth;
    before.current = count;
  }, [count]);
  if (!count) return null;
  return (
    <div
      ref={row}
      role="group"
      aria-label="Attachments"
      onKeyDown={keepDelete}
      onWheel={(e) => {
        if (!e.deltaX) e.currentTarget.scrollLeft += e.deltaY;
      }}
      className="no-scrollbar -my-1 -mr-2.5 -ml-1 flex scroll-px-1 gap-1.5 overflow-x-auto py-1 pr-2.5 pl-1"
    >
      {attachments.map((a, i) => (
        <Tile key={a.path} list={attachments} at={i} removable />
      ))}
      {adding > 0 && (
        <span role="status" aria-label={adding === 1 ? "Adding a file" : `Adding ${adding} files`} className="flex gap-1.5">
          {Array.from({ length: adding }, (_, i) => (
            <span key={i} className="flex h-10 w-10 shrink-0 items-center justify-center rounded-[7px] bg-white/[.08] text-muted">
              <Loader2 size={14} className="animate-spin" />
            </span>
          ))}
        </span>
      )}
    </div>
  );
}

/** What went with a message, as one row of small pictures. */
export function SentAttachments({ attachments }: { attachments: Attachment[] }) {
  const { look, show, close } = useContext(Looks);
  const shown = attachments.length > SENT_MOST ? SENT_MOST - 1 : attachments.length;
  const more = attachments.length - shown;
  const open = look?.list === attachments && look.at >= shown;
  return (
    <div role="group" aria-label="Attached" onKeyDown={keepDelete} className="flex w-max gap-1">
      {attachments.slice(0, shown).map((a, i) => (
        <Tile key={a.path} list={attachments} at={i} />
      ))}
      {more > 0 && (
        <button
          type="button"
          data-attachment
          aria-label={`Show ${more} more`}
          aria-expanded={open}
          title={attachments
            .slice(shown)
            .map((a) => a.name)
            .join("\n")}
          onClick={(e) => (open ? close() : show(attachments, shown, e.currentTarget))}
          className={`tabular h-10 w-10 shrink-0 rounded-[7px] bg-raised text-[12px] font-semibold text-secondary hover:bg-[#35353a] active:brightness-75 ${open ? "border-2 border-accent" : ""}`}
        >
          +{more}
        </button>
      )}
    </div>
  );
}
