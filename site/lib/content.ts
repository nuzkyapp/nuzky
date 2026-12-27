// Copy that the pages, the structured data for search engines and the Markdown for AI agents all share,
// so a fact changes in one place. It is written for creators who edit their videos, not for developers.

import captionStyles from "../../assets/presets/captions.json";

export const captionStyleCount = captionStyles.length;

export const updateSteps = "Choose Update to install and restart. If Nuzky can't update itself, it offers a download from GitHub.";

export type Faq = { q: string; a: string; link?: { label: string; href: string } };

export const maker = { name: "Tomáš Mach", photo: "/media/tomas.jpg", role: "Makes videos, builds Nuzky" };

// Why Nuzky exists, in Tomáš's words. Every line is his own experience, so keep it first person and true.
export const makerNote = [
  "I make talking-head videos for Instagram and TikTok. Talking is the fun part. Then come two or three hours of writing captions and cutting out every um, every pause and every retake.",
  "CapCut's cheapest paid plan costs 700 CZK a month here in Czechia, about $30. And its Czech captions were so bad that I retyped most of them anyway.",
  "So I'm building the editor I wanted. AI on your computer writes the captions, with the model that knows your language best and the names you actually say. The ChatGPT or Claude you already pay for makes the rough cut. It doesn't make videos for you. It does the boring part.",
  "Nuzky is free, and it stays free. There's no paid plan coming. The code is public, so nobody can take the free version away. Not even me.",
];

// What comes over from a CapCut draft (docs/INTERACTION.md, CapCut drafts). Keep the list to what the import reads.
export const capcutDraftParts = "Clips, cuts, speed, volume, keyframes, texts, captions and transitions";

export const faq: Faq[] = [
  {
    q: "Which computers does it run on?",
    a: "Macs with Apple silicon and macOS 15 or newer. 64-bit Intel or AMD PCs with Linux and glibc 2.39 or newer, like Ubuntu 24.04. Windows 10 or 11 on a 64-bit Intel or AMD PC. Intel Macs, and Windows or Linux on ARM, aren't supported.",
    link: { label: "See the downloads", href: "#download" },
  },
  {
    q: "Can I open my CapCut projects?",
    a: `Yes, drafts from CapCut on a Mac or a Windows PC. Find them on Nuzky's home screen, or choose New project, then From a CapCut draft. ${capcutDraftParts} come over, a list names anything that didn't, and the draft in CapCut stays as it was.`,
  },
  {
    q: "Is Nuzky really free?",
    a: "Yes. No subscription, no watermark on your videos, no sign-up and no paid plan coming. The code is public, so it stays free. If you let AI do the cutting, it runs on the ChatGPT or Claude plan you already have.",
  },
  {
    q: "How is Nuzky different from CapCut?",
    a: "Nothing in Nuzky is locked behind a paid plan, so export never asks you to upgrade. It's made for editing on a computer, and it opens your CapCut drafts. CapCut has more templates and effects, and a phone app.",
    link: { label: "Compare Nuzky and CapCut", href: "/capcut-alternative" },
  },
  {
    q: "Are the auto captions free?",
    a: `Yes, with no limit. AI on your computer writes them from what you say. Pick the model that's best for your language, give it the names and words you use, and fix anything it still gets wrong. Then pick one of ${captionStyleCount} styles or your own, and make the spoken word light up.`,
  },
  {
    q: "Can AI edit the video for me?",
    a: "Yes, if you want it to. Type what you want, like “cut the ums and pauses and add captions”, and watch it edit in the app. Stop it any time, and one undo takes it all back. Sign in with ChatGPT inside Nuzky to use the plan you already pay for, with no terminal, or connect Claude Code or Codex. You can edit, caption and export without an AI agent.",
  },
  {
    q: "How do updates work?",
    a: `${updateSteps} If you keep editing during an in-app download, Nuzky waits for you to click Restart to update. On Linux, a .deb update may ask for your password.`,
  },
  {
    q: "Are my videos private?",
    a: "Editing, captions and export run on your computer. If you ask an AI agent to edit, its provider can receive your messages, project details, the transcript and frames the agent checks.",
  },
  {
    q: "Will videos from my phone work?",
    a: "Yes. iPhone and Android videos open the right way up, selfies included, and every cut lands on the exact frame you picked.",
  },
  {
    q: "Is it ready for TikTok, Reels, Shorts and YouTube?",
    a: "Yes. Set the aspect ratio to 9:16 and pick the Reels & TikTok preset in Export for 1080 × 1920 video with the volume levelled for social apps. For widescreen YouTube videos, set it to 16:9 and export up to 4K.",
  },
  {
    q: "Who makes Nuzky?",
    a: "Tomáš Mach, a creator from Czechia who got tired of spending hours on captions and rough cuts. The name comes from nůžky, Czech for scissors.",
  },
];

// For search engines and AI agents, which want the full picture.
export const features = [
  "Opens CapCut drafts from your computer, with their clips, cuts, speed, volume, keyframes, texts, captions and transitions",
  "Vertical 9:16 canvas, plus 16:9, 1:1 and 4:5, and Reframe, which keeps the speaker's face in frame when the ratio changes",
  "Opens phone and camera footage, including HEVC, H.264, variable frame rate, rotated and front camera video",
  "Magnetic main track with overlay video, audio and text tracks",
  "Trim, split, move, copy and paste with snapping, undo and redo, and Versions to bring back an earlier state",
  "Delete words in the transcript to cut the video, or save the transcript as text with or without timestamps",
  "Remove retakes and pauses, including filler words inside sentences and hesitations the transcript doesn't show",
  "Keyframes, speed, entry and exit animations, transitions and filter presets",
  "Text with outline, background box, colour, position, rotation and opacity, plus built-in stickers and emoji that work offline",
  `Auto captions on your computer with no limit, a choice of models for your language, a list of the names and words you use, ${captionStyleCount} caption styles plus your own, key word colours and a highlight on the spoken word`,
  "Clean voice, Reduce echo, Even out volume and Match loudness",
  "Background: blur, a colour or an image behind the person in a video",
  "Reels from a long video: AI finds the moments, you trim them by words, and each becomes its own 9:16 project",
  "Covers and thumbnails: a 9:16 cover and a 16:9 YouTube thumbnail with text behind the person, Pick for me and Make it with AI",
  "A sound library of CC0 and CC BY music and effects from Openverse and Freesound, with credits to copy, and built-in effects that work offline",
  "Music and video from a YouTube or YouTube Music link you have the rights to, video up to 1080p",
  "Real-time preview with sound",
  "Export the whole timeline or a range as MP4 video (720p to 4K, no watermark) or audio alone (WAV, FLAC, M4A or MP3)",
  "Reels and TikTok preset: 1080 × 1920 at 30 fps, sound levelled to −14 LUFS",
  "Saves after every edit and recovers after a crash",
  "AI editing in the app: sign in with ChatGPT, or use Claude Code, Codex or any MCP client, with one undo per run",
  "Learns how a creator edits from their finished cuts or CapCut drafts into an EDIT.md that agents follow",
  updateSteps,
];
