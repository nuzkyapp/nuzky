import { createContext, useContext, useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { ChevronLeft, ChevronRight, Film, Image as ImageIcon, Loader2, X } from "lucide-react";
import { attachmentPicture, detach, type Attachment } from "../../lib/agent";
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
  bottom: number;
}

const Looks = createContext<{ look: Look | null; show: (list: Attachment[], at: number, from: HTMLElement) => void }>({ look: null, show: () => {} });

const kindName = (a: Attachment) => (a.kind === "video" ? "Video" : "Picture");

/** The conversation and the field, over which a click on an attachment shows it larger. */
export function AttachmentLooks({ children }: { children: ReactNode }) {
  const box = useRef<HTMLDivElement>(null);
  const [look, setLook] = useState<Look | null>(null);
  const show = (list: Attachment[], at: number, from: HTMLElement) => {
    // The same picture again closes it.
    if (look && look.from === from) return setLook(null);
    const area = box.current!.getBoundingClientRect();
    const field = box.current!.querySelector("[data-spot=ai-field]")?.getBoundingClientRect();
    const over = field ? area.bottom - field.top : 0;
    setLook({ list, at, from, bottom: area.height - over < LOOK_ROOM ? 8 : over + 8 });
  };
  return (
    <Looks.Provider value={{ look, show }}>
      <div ref={box} className="relative flex min-h-0 flex-1 flex-col">
        {children}
        {look && <LargerLook look={look} go={(at) => setLook({ ...look, at })} close={() => setLook(null)} />}
      </div>
    </Looks.Provider>
  );
}

function LargerLook({ look, go, close }: { look: Look; go: (at: number) => void; close: () => void }) {
  const card = useRef<HTMLDivElement>(null);
  const { list, at, from } = look;
  const shown = list[at];
  const step = (by: number) => go((at + by + list.length) % list.length);
  useEffect(() => card.current?.focus(), [from]);
  useEffect(() => {
    const down = (e: PointerEvent) => {
      const target = e.target as Element;
      if (!card.current?.contains(target) && !target.closest("[data-attachment]")) close();
    };
    window.addEventListener("pointerdown", down, true);
    return () => window.removeEventListener("pointerdown", down, true);
  });
  const leave = () => {
    close();
    if (from.isConnected) from.focus();
  };
  const onKey = (e: KeyboardEvent<HTMLDivElement>) => {
    const own = e.target === e.currentTarget;
    if (e.key === "Escape" || (e.key === " " && own)) leave();
    else if (e.key === "ArrowLeft" && list.length > 1) step(-1);
    else if (e.key === "ArrowRight" && list.length > 1) step(1);
    else return;
    // The editor's own arrows and Space rest while it is open.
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
        {shown.durationUs ? <span className="tabular shrink-0 text-tertiary">{formatLength(shown.durationUs)}</span> : null}
        {list.length > 1 && (
          <span className="flex shrink-0 items-center">
            <IconButton label="Previous (←)" onClick={() => step(-1)} className="h-7 w-7" quiet>
              <ChevronLeft size={15} />
            </IconButton>
            <span className="tabular text-tertiary" role="status">
              {at + 1} of {list.length}
            </span>
            <IconButton label="Next (→)" onClick={() => step(1)} className="h-7 w-7" quiet>
              <ChevronRight size={15} />
            </IconButton>
          </span>
        )}
        <IconButton label="Close (Esc)" onClick={leave} className="h-7 w-7" quiet>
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
        <img src={picture} alt="" className="max-h-[320px] min-h-0 w-full rounded-lg bg-stage object-contain" />
      ) : (
        <span className="flex h-40 items-center justify-center rounded-lg bg-stage text-muted">{failed ? <ImageIcon size={20} /> : <Loader2 size={18} className="animate-spin" />}</span>
      )}
      {failed && (
        <p role="status" className="shrink-0 px-1.5 pt-1.5 text-[12px] text-muted">
          The file can't be read any more.
        </p>
      )}
    </>
  );
}

function Tile({ list, at, removable = false }: { list: Attachment[]; at: number; removable?: boolean }) {
  const { look, show } = useContext(Looks);
  const a = list[at];
  const length = a.kind === "video" && a.durationUs ? formatLength(a.durationUs) : null;
  return (
    <span className="group/tile relative h-10 w-10 shrink-0">
      <button
        type="button"
        data-attachment
        aria-label={`${kindName(a)} ${a.name}`}
        aria-expanded={!!look && look.list[look.at].path === a.path && look.list.includes(a)}
        title={a.name}
        onClick={(e) => {
          e.stopPropagation();
          show(list, at, e.currentTarget);
        }}
        onKeyDown={(e) => {
          if (!removable || (e.key !== "Delete" && e.key !== "Backspace")) return;
          // Not the selected clips, which the editor's Delete would take.
          e.preventDefault();
          e.stopPropagation();
          e.currentTarget.closest<HTMLElement>("[data-spot=ai-field]")?.querySelector("textarea")?.focus();
          detach(a.path);
        }}
        className="relative block h-full w-full overflow-hidden rounded-[7px] bg-raised"
      >
        {a.preview ? (
          <img src={a.preview} alt="" className="h-full w-full object-cover" />
        ) : (
          <span className="flex h-full items-center justify-center text-muted">{a.kind === "video" ? <Film size={15} /> : <ImageIcon size={15} />}</span>
        )}
        <span className="absolute inset-0 rounded-[7px] border border-white/10" />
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
      onWheel={(e) => {
        if (!e.deltaX) e.currentTarget.scrollLeft += e.deltaY;
      }}
      className="no-scrollbar -my-1 -mr-2.5 -ml-1 flex gap-1.5 overflow-x-auto py-1 pr-2.5 pl-1"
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
  const { show } = useContext(Looks);
  const shown = attachments.length > SENT_MOST ? SENT_MOST - 1 : attachments.length;
  const more = attachments.length - shown;
  return (
    <div role="group" aria-label="Attached" className="flex w-max gap-1">
      {attachments.slice(0, shown).map((a, i) => (
        <Tile key={a.path} list={attachments} at={i} />
      ))}
      {more > 0 && (
        <button
          type="button"
          data-attachment
          aria-label={`Show ${more} more`}
          title={attachments
            .slice(shown)
            .map((a) => a.name)
            .join("\n")}
          onClick={(e) => show(attachments, shown, e.currentTarget)}
          className="tabular h-10 w-10 shrink-0 rounded-[7px] bg-raised text-[12px] font-semibold text-secondary hover:bg-[#35353a]"
        >
          +{more}
        </button>
      )}
    </div>
  );
}
