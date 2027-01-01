// Pages that each answer one thing people search for. The HTML, the structured data and the Markdown for AI
// agents are all built from this copy. Every claim comes from docs/INTERACTION.md, so check it there first.

import type { EditorFocus } from "@/components/EditorMock";
import { type Faq, capcutDraftParts, captionStyleCount } from "./content";

export type Guide = {
  path: string;
  /** Links and breadcrumbs. */
  name: string;
  /** What search results show. It names what people search for. */
  title: string;
  description: string;
  heading: [string, string];
  /** Over the steps, in the page's own words. */
  stepsHeading: [string, string];
  intro: string;
  focus: EditorFocus;
  steps: { title: string; text: string }[];
  details: string[];
  faq: Faq[];
};

export const captionLanguages = "Czech, Slovak, English, German, Polish, Spanish, French, Italian and Ukrainian";

export const guides: Guide[] = [
  {
    path: "/auto-captions",
    name: "Auto captions",
    title: "Free auto captions for TikTok, Reels and Shorts, no watermark",
    description:
      "Nuzky writes captions from what you say, on your computer, with no limit and no watermark. Fix any word, pick a style and export for TikTok, Reels or Shorts.",
    heading: ["Free auto captions.", "Written on your computer."],
    stepsHeading: ["You talk.", "Nuzky types."],
    intro:
      "Nuzky is a free video editor that writes your captions from what you say. AI runs on your computer, so your video is never uploaded and there is no limit on how many videos you caption.",
    focus: "captions",
    steps: [
      {
        title: "Open your video",
        text: "Drop in a video from your phone or camera. iPhone and Android videos open the right way up, selfies included.",
      },
      {
        title: "Pick the language",
        text: `Nuzky captions ${captionLanguages}. Pick yours or let Nuzky detect it, then pick Balanced or Most accurate.`,
      },
      {
        title: "Generate the captions",
        text: "Choose 1, 2 or 3 words per caption, or whole phrases. Nuzky measures in the sound where each word starts and ends, in every language it captions.",
      },
      {
        title: "Fix and style them",
        text: `Double-click a misheard word in the transcript and type it. Pick one of ${captionStyleCount} styles or your own, colour key words and light up the spoken word.`,
      },
      {
        title: "Export for Reels, TikTok or Shorts",
        text: "Export a vertical 1080 × 1920 video with no watermark, or widescreen up to 4K for YouTube.",
      },
    ],
    details: [
      "Free, with no limit on videos or minutes",
      "Nuzky recognises speech on your computer without uploading your recording",
      "Once you download the models for your language, captions work offline",
      "On a 9:16 video, the default caption layout leaves room for the TikTok and Instagram controls",
      "Cut words out later and the captions follow the cut",
      "A word you corrected stays corrected when you generate the captions again",
    ],
    faq: [
      {
        q: "Are the auto captions really free?",
        a: "Yes. There's no subscription, no credits and no watermark, and no limit on how many videos you caption. Nuzky is free and open source.",
      },
      {
        q: "Which languages can it caption?",
        a: `${captionLanguages}. Or choose Detect automatically and Nuzky works out the language itself.`,
      },
      {
        q: "Is my video uploaded to make the captions?",
        a: "No. Nuzky downloads a speech model and a voice detector. It also downloads a word timing model. Your recording stays on your computer.",
      },
      {
        q: "What if it gets a word wrong?",
        a: "Double-click the word in the transcript, or select it and press F2, and type what you said. The captions change with it, and the word stays corrected when you generate them again.",
      },
      {
        q: "Will the captions hide behind TikTok's buttons?",
        a: "On a 9:16 video, captions wrap inside the safe area by default. Check their position if you move them or use a custom width.",
      },
    ],
  },
  {
    path: "/remove-filler-words",
    name: "Remove filler words",
    title: "Remove filler words, pauses and retakes from video",
    description:
      "Cut filler words, long pauses and retakes out of a talking-head video in one click, or delete words from the transcript. Free, open source and easy to undo.",
    heading: ["Cut the ums and retakes.", "In one click."],
    stepsHeading: ["Say it as many times as you need.", "Nuzky looks for the best take."],
    intro:
      "Nuzky turns your recording into text. Then one button cuts the retakes it finds, the filler words and the long pauses, and you edit the rest like a document. It's free, and one undo takes the whole cut back.",
    focus: "edit",
    steps: [
      {
        title: "Transcribe the video",
        text: "Nuzky writes down every word you say, on your computer. Pauses show as chips with their length.",
      },
      {
        title: "Remove retakes and pauses",
        text: "One button looks for sentences you said more than once and keeps the best take. It also cuts filler words and hesitations, and shortens long pauses to the length you set.",
      },
      {
        title: "Delete what else should go",
        text: "Select words in the transcript and press Delete. The video cuts with them, and so do the captions.",
      },
      {
        title: "Check it and export",
        text: "It can miss a retake or cut words you wanted. What it cut stays in the transcript, struck through, so you can bring any of it back. Save the edited transcript as text with or without timestamps, then export for Reels, TikTok, Shorts or YouTube.",
      },
    ],
    details: [
      "Keeps the best take of a sentence you said again: whole, without stumbles, then the latest. One click keeps another",
      "Finds hesitation sounds like “um”, “ähm” or “euh” in each language, and ones the transcript didn't write",
      "Long pauses shrink to the length you set, 0.5 s by default",
      "Two sentences that differ in a number or a “not” both stay",
      "Every cut keeps a little silence around the words, so no syllable gets clipped",
      "Captions and overlays stay in sync with every cut",
    ],
    faq: [
      {
        q: "Which languages does it work in?",
        a: "Retakes, hesitations and pauses are cut in every language Nuzky transcribes. Each language has its own list of hesitation sounds, so a German “um”, which means “around”, stays. Words that only sometimes fill a sentence are cut in English and Czech and only pointed at in the others.",
      },
      {
        q: "Does it find every retake?",
        a: "No. It misses some, for example when you changed the sentence the second time, said something else in between or broke off after a few words. It can also cut words you meant to keep, so read the transcript after the cut.",
      },
      {
        q: "Can I undo it?",
        a: "Yes. The whole cleanup is one step, so one undo brings everything back.",
      },
      {
        q: "Can AI do the rough cut for me?",
        a: "Yes. Ask ChatGPT or Claude in Nuzky to cut the ums and pauses and keep the best takes, and watch it edit. It runs on the plan you already pay for.",
        link: { label: "AI video editing in Nuzky", href: "/ai-video-editor" },
      },
      {
        q: "Is it free?",
        a: "Yes. Nuzky is free and open source, with no subscription, no watermark and no AI credits to buy.",
        link: { label: "Compare Nuzky and Descript", href: "/descript-alternative" },
      },
    ],
  },
  {
    path: "/ai-video-editor",
    name: "AI video editor",
    title: "AI video editor that works with ChatGPT and Claude",
    description:
      "Ask ChatGPT, Claude Code or Codex to cut your video and watch it edit in Nuzky, a free, open source video editor. It runs on the plan you already pay for.",
    heading: ["Your ChatGPT or Claude.", "Editing your video."],
    stepsHeading: ["Tell it what to cut.", "Watch it cut."],
    intro:
      "Nuzky is a free, open source video editor that AI can edit for you. Type what you want, like “cut the ums and pauses, add captions and music”, and watch it work in the open project. Stop it any time, and one undo takes the whole run back.",
    focus: "edit",
    steps: [
      {
        title: "Pick your AI",
        text: "Sign in with ChatGPT inside Nuzky, with no terminal. Or use Claude Code, Codex or OpenCode, or connect Claude Desktop, Cursor or any MCP client.",
      },
      {
        title: "Say what you want",
        text: "Cut the ums and long pauses, keep the best takes, add captions, put music under the video, export for Reels. Attach a screenshot or a video if it helps.",
      },
      {
        title: "Watch it edit",
        text: "The AI edits the project open in Nuzky while you watch. Your controls lock while it works, with a Stop button.",
      },
      {
        title: "Keep it or undo it",
        text: "Every change goes through the same undo as yours, and one undo takes the whole run back.",
      },
    ],
    details: [
      "Runs on the ChatGPT or Claude plan you already have, with no credits to buy",
      "Pick the model and how hard it thinks, and come back to past chats",
      "Learns how you edit from your finished videos or CapCut drafts, and writes it into an EDIT.md that every AI follows",
      "Your videos stay on your computer. The AI sees what's said in them and the frames it checks",
      "You can edit, caption and export without an AI agent",
    ],
    faq: [
      {
        q: "Do I need to pay for AI credits?",
        a: "No. Nuzky uses the ChatGPT or Claude plan you already pay for. Nuzky itself is free.",
      },
      {
        q: "Does it work without a terminal?",
        a: "Yes. Sign in with ChatGPT inside Nuzky and type in its AI panel. Claude Code, Codex and OpenCode need to be installed on your computer.",
      },
      {
        q: "Can AI ruin my project?",
        a: "No. You see every change as it happens, Stop ends the run within seconds, and one undo takes the whole run back. Your original videos are never changed.",
      },
      {
        q: "Can it open my CapCut drafts?",
        a: `Yes, drafts from CapCut on a Mac or a Windows PC. ${capcutDraftParts} come over. Then press Finish with AI to hand the rest to ChatGPT or Claude.`,
        link: { label: "Nuzky vs CapCut", href: "/capcut-alternative" },
      },
    ],
  },
];

export const guide = (path: string) => guides.find((g) => g.path === path)!;
