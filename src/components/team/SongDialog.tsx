import { useEffect, useRef } from "react";
import { AlertCircle } from "lucide-react";
import { answerSong, useSongs } from "../../lib/songs";
import { useSounds } from "../../lib/sounds";
import { Button, LockReason, ProgressBar, trapTab } from "../ui";
import { Nowrap } from "../YoutubeDialog";

/** Asked once, before the first song of a team or a template downloads: whose its rights are, and yt-dlp where it is missing. */
export function SongDialog() {
  const asked = useSongs((s) => s.asked);
  const progress = useSounds((s) => s.progress["yt-dlp"] ?? 0);
  const dialog = useRef<HTMLDialogElement>(null);
  const open = !!asked;
  useEffect(() => {
    const d = dialog.current;
    if (!d) return;
    if (!open) return void (d.open && d.close());
    if (!d.open) {
      d.showModal();
      d.focus();
    }
  }, [open]);
  const { rights, tool } = asked?.setup ?? { rights: true, tool: "ready" };
  const missing = tool === "install" || tool === "onComputer";
  return (
    <dialog
      data-exit
      ref={dialog}
      tabIndex={-1}
      aria-labelledby="song-title"
      aria-describedby="song-text"
      onCancel={(e) => {
        e.preventDefault();
        void answerSong(false);
      }}
      onKeyDown={(e) => {
        e.stopPropagation();
        if (e.key === "Enter" && e.target === e.currentTarget && !missing) void answerSong(true);
        trapTab(e);
      }}
      className="dialog-in overlay overlay-solid fixed inset-0 m-auto w-[440px] max-w-[calc(100vw-48px)] rounded-[20px] p-6 text-fg outline-none backdrop:bg-black/45"
    >
      {/* Answering edits no project, so an agent's run does not lock it. */}
      <LockReason.Provider value={null}>
        <h2 id="song-title" className="text-[17px] font-semibold leading-[22px] tracking-[-0.025em] [overflow-wrap:anywhere]">
          {missing ? "Songs from YouTube need yt-dlp" : `Download ${asked?.title ?? "the song"} from YouTube?`}
        </h2>
        <div id="song-text" className="mt-2 flex flex-col gap-2 text-[13px] leading-[19px] text-fg/85">
          {missing ? (
            <p>
              Install <Nowrap>yt-dlp</Nowrap>, a free tool, on this computer and try again.
            </p>
          ) : (
            <>
              <p>
                Nuzky downloads only the sound, with <Nowrap>yt-dlp</Nowrap> on this computer.{tool === "download" && " It gets that free tool first."}
              </p>
              {!rights && <p>You're responsible for having the rights to the music and for following YouTube's Terms of Service. A video with a copyrighted song can be muted, blocked or demonetized.</p>}
            </>
          )}
        </div>
        {asked?.installing && (
          <div className="mt-4 flex flex-col gap-1.5 text-[12px] text-muted" role="status">
            <span className="tabular">Downloading yt-dlp… {Math.round(progress * 100)}%</span>
            <ProgressBar value={progress} label="Downloading yt-dlp" />
          </div>
        )}
        {asked?.error && (
          <p role="alert" className="mt-4 flex items-start gap-2 text-[12px] text-fg">
            <AlertCircle size={14} className="mt-px shrink-0 text-danger" /> {asked.error}
          </p>
        )}
        <div className="mt-6 flex justify-end gap-2">
          <Button pill variant={missing ? "primary" : "secondary"} onClick={() => void answerSong(false)}>
            {missing ? "Close" : "Cancel"}
          </Button>
          {!missing && (
            <Button pill variant="primary" disabled={asked?.installing} disabledReason="yt-dlp is downloading" onClick={() => void answerSong(true)}>
              {asked?.error ? "Try again" : rights ? "Download" : "I understand, download"}
            </Button>
          )}
        </div>
      </LockReason.Provider>
    </dialog>
  );
}
