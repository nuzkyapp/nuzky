import { useEffect, useState } from "react";
import { create } from "zustand";
import { api, errorText, plainError } from "./api";
import { anyAgent, send, sendBlocked, useAgent } from "./agent";
import { useDock } from "./dock";
import { useSpeech } from "./speech";
import { aiLocked, projectDuration, useEditor } from "./store";
import { closeVoiceover, useVoiceover } from "./voiceover";
import { FIND_CHAPTERS, MIN_CHAPTERS_VIDEO_US, renamed } from "./transcript";
import type { ChapterList } from "./types";
import { sameTimeline } from "./timelineViews";

interface ChaptersState {
  /** The Chapters region of the Transcript tab is open. */
  open: boolean;
  /** Suggest chapters sent its message and the agent is answering it. */
  finding: boolean;
  /** The chapter whose title takes focus once the region shows it. */
  focus: number | null;
}

export const useChapters = create<ChaptersState>(() => ({ open: false, finding: false, focus: null }));

/** Why the chapters cannot show in the Transcript tab now, or null. */
export function chaptersBlocked(): string | null {
  const { phase } = useVoiceover.getState();
  return phase === "countdown" || phase === "recording" || phase === "stopping" ? "Stop recording the voiceover first" : null;
}

/** Shows the chapters in the Transcript tab, with the title of chapter `focus` ready to type in; an idle voiceover gives the pane back. */
export function openChapters(focus: number | null = null) {
  if (chaptersBlocked()) return;
  if (useVoiceover.getState().phase !== "closed") void closeVoiceover();
  useEditor.setState({ panelTab: "transcript" });
  useChapters.setState({ open: true, focus });
}

/** Why Suggest chapters cannot ask the AI panel's agent now, or null. */
export function suggestBlocked(durationUs: number): string | null {
  if (durationUs < MIN_CHAPTERS_VIDEO_US) return "YouTube shows chapters only in a video of 30 s or more";
  if (useAgent.getState().agents && !anyAgent()) return "Sign in with ChatGPT first, or install Claude Code or Codex";
  return sendBlocked(false);
}

/** Asks the AI panel's agent for chapters; they show up as it proposes them. */
export function suggestChapters() {
  const snap = useEditor.getState().snap;
  if (!snap || aiLocked()) return;
  useAgent.setState({ thumbnail: false });
  if (suggestBlocked(projectDuration(snap.project))) return;
  useDock.setState({ open: true });
  useChapters.setState({ finding: true });
  void send(FIND_CHAPTERS, "project", undefined, { type: "chapters" });
}

useEditor.subscribe(function showSuggestedChapters(s, prev) {
  const count = (snap: typeof s.snap) => snap?.project?.chapters?.length ?? 0;
  if (sameTimeline(s.snap, prev.snap) && count(prev.snap) === 0 && count(s.snap) > 0) useChapters.setState({ open: true });
});

useAgent.subscribe(function endFindingWithTheAnswer(s, prev) {
  if (prev.status !== "idle" && s.status === "idle" && useChapters.getState().finding) useChapters.setState({ finding: false });
});

/** Renames the chapters, as one undo step; an empty title keeps the one before. */
export function renameChapters(titles: string[]) {
  return useEditor.getState().edit((project) => {
    const chapters = renamed(project.chapters ?? [], titles);
    return chapters && { type: "setChapters", chapters };
  });
}

/** One request in flight serves every view that asks for the same revision; a settled one is asked again. */
let fetching: { at: string; list: Promise<ChapterList> } | null = null;
/** The last list that arrived, so a view shown again for the same revision starts from it rather than from nothing. */
let arrived: { at: string; list: ChapterList } | null = null;

/** The project's chapters as the video plays them now, asked again after every edit and recognition. */
export function useChapterList(): { list: ChapterList | null; error: string | null } {
  const revision = useEditor((s) => s.snap?.revision);
  const epoch = useEditor((s) => s.snap?.sessionEpoch);
  const has = useEditor((s) => (s.snap?.project.chapters?.length ?? 0) > 0);
  const recognised = useSpeech((s) => s.stored);
  const at = `${epoch} ${revision} ${recognised}`;
  const [state, setState] = useState<{ at: string; list: ChapterList | null; error: string | null }>(() => (arrived?.at === at ? { at, list: arrived.list, error: null } : { at: "", list: null, error: null }));
  useEffect(() => {
    if (!has) return;
    let live = true;
    if (fetching?.at !== at) {
      const request = { at, list: api.chapterList() };
      fetching = request;
      const done = () => {
        if (fetching === request) fetching = null;
      };
      request.list.then(done, done);
    }
    fetching!.list.then(
      (list) => {
        arrived = { at, list };
        if (live) setState({ at, list, error: null });
      },
      (e) => live && setState({ at, list: null, error: plainError(errorText(e)) }),
    );
    return () => {
      live = false;
    };
  }, [at, has]);
  if (!has) return { list: null, error: null };
  return state.at.split(" ")[0] === `${epoch}` ? state : { list: null, error: null };
}
