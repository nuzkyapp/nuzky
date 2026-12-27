import Image from "next/image";
import { ChevronRight, CircleMinus, Film, FolderPlus, LayoutGrid, LayoutTemplate, Scissors, Sparkles } from "lucide-react";
import { SectionHeading } from "./SectionHeading";
import { capcutDraftParts } from "@/lib/content";

// The home screen's CapCut drafts page and the dialog the app shows after opening one (docs/INTERACTION.md,
// CapCut drafts). Both are pictures of the app, so they are hidden from screen readers; the steps under them say it.
const drafts = [
  { src: "/media/ugc.jpg", name: "Talking reel", when: "Yesterday", length: "00:41" },
  { src: "/media/selfie.jpg", name: "Selfie Q&A", when: "Saturday", length: "00:28" },
  { src: "/media/reel-hike.jpg", name: "Ridge sunrise", when: "Oct 12", length: "00:30" },
];

const notCarried = ["Color adjustments", "Effects", "Transition: Woosh"];

function Step({ n, text, children }: { n: number; text: string; children: React.ReactNode }) {
  return (
    <div className="flex flex-col gap-6">
      <div className="flex flex-col items-center justify-center lg:h-[340px]">{children}</div>
      <div className="flex items-start gap-3">
        <span aria-hidden className="flex size-6 shrink-0 items-center justify-center rounded-full text-[12px] font-semibold ring-1 ring-inset ring-white/20">
          {n}
        </span>
        <p className="text-[15px] leading-[1.45] text-fg/85">{text}</p>
      </div>
    </div>
  );
}

const pages = [
  [LayoutGrid, "All projects"],
  [LayoutTemplate, "Templates"],
  [Scissors, "Your style"],
  [Film, "CapCut drafts"],
] as const;

function Home() {
  return (
    <div aria-hidden className="flex w-full max-w-[470px] gap-3.5 overflow-hidden rounded-[16px] bg-window p-1.5 text-left ring-1 ring-white/10">
      <div className="app-pane hidden w-[136px] shrink-0 flex-col gap-0.5 p-1.5 text-[11px] font-medium sm:flex">
        {pages.map(([I, name]) => {
          const on = name === "CapCut drafts";
          return (
            <span key={name} className={`flex h-7 items-center gap-2 rounded-[7px] px-2 ${on ? "bg-white/[0.1]" : "text-fg/80"}`}>
              <I className={`size-3 ${on ? "" : "text-muted"}`} />
              <span className="flex-1 whitespace-nowrap">{name}</span>
              {on && <span className="font-normal tabular-nums text-muted">{drafts.length}</span>}
            </span>
          );
        })}
      </div>
      <div className="flex min-w-0 flex-1 flex-col p-2">
        <div className="flex items-start justify-between gap-2">
          <span className="flex min-w-0 flex-col gap-0.5">
            <span className="text-[15px] font-semibold leading-[1.2] tracking-[-0.02em]">CapCut drafts</span>
            <span className="truncate text-[10px] text-muted">3 drafts on this computer</span>
          </span>
          <span className="flex h-[26px] shrink-0 items-center gap-1.5 rounded-full bg-white/[0.045] px-2.5 text-[10px] font-medium ring-1 ring-inset ring-white/[0.08]">
            <FolderPlus className="size-3 text-muted" />
            Add a draft folder…
          </span>
        </div>
        <div className="mt-4 grid grid-cols-3 gap-2.5">
          {drafts.map((d, i) => (
            <div key={d.name} className="flex min-w-0 flex-col">
              <div className={`relative aspect-square overflow-hidden rounded-[8px] bg-stage ${i === 0 ? "outline-2 outline-offset-1 outline-accent" : "outline-1 -outline-offset-1 outline-white/[0.07]"}`}>
                <Image src={d.src} alt="" fill sizes="120px" className="object-cover object-[50%_20%]" />
                <span className="absolute bottom-1.5 right-1.5 rounded-[5px] bg-black/65 px-[5px] py-px font-timecode text-[9px] font-semibold">{d.length}</span>
              </div>
              <span className="mt-2 truncate text-[11px] font-semibold leading-[1.3]">{d.name}</span>
              <span className="text-[10px] leading-[1.4] text-muted">{d.when}</span>
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}

function Opened() {
  return (
    <div aria-hidden className="w-full max-w-[470px] rounded-[18px] bg-[#1c1c1f] p-5 text-left shadow-[0_24px_60px_rgb(0_0_0/0.55)] ring-1 ring-white/10 sm:p-6">
      <p className="text-[16px] font-semibold tracking-[-0.01em] sm:text-[17px]">Opened “Talking reel” from CapCut</p>
      <p className="mt-1.5 text-[13px] leading-[1.5] text-fg/75">7 clips, 1 sound, 3 captions, 1 title and 1 zoom came over. These did not:</p>
      <ul className="mt-3 rounded-[12px] bg-white/[0.035] px-3 ring-1 ring-inset ring-white/[0.07]">
        {notCarried.map((t, i) => (
          <li key={t} className={`flex h-9 items-center gap-2.5 text-[13px] ${i > 0 ? "border-t border-white/[0.06]" : ""}`}>
            <CircleMinus className="size-[15px] text-muted" />
            {t}
          </li>
        ))}
      </ul>
      <div className="mt-5 flex flex-wrap items-center gap-x-2 gap-y-3">
        <span className="mr-auto text-[12px] text-muted">The draft in CapCut stays as it was.</span>
        <span className="capsule flex h-8 items-center gap-1.5 rounded-full px-3 text-[12.5px] font-medium">
          <Sparkles className="size-3.5" />
          Finish with AI
        </span>
        <span className="flex h-8 items-center rounded-full bg-accent-strong px-4 text-[12.5px] font-medium text-white">Done</span>
      </div>
    </div>
  );
}

const facts = [
  ["What comes over", `${capcutDraftParts}.`],
  ["Your draft stays as it was", "Nuzky makes its own project from the draft. Nothing changes in CapCut."],
] as const;

export function CapcutDrafts() {
  return (
    <section id="capcut" className="mx-auto w-full max-w-[1240px] scroll-mt-10 px-5 pt-32 sm:pt-[180px]">
      <SectionHeading center first="Your CapCut drafts open here." second="With the cuts, captions and keyframes." />
      <p className="mx-auto mt-6 max-w-[640px] text-center text-[17px] leading-[1.55] text-muted">
        On a Mac or a Windows PC, Nuzky&apos;s home screen lists your CapCut drafts. Open one and keep editing where you left off, in an editor that never asks you to upgrade.
      </p>

      <div className="surface mt-12 grid gap-10 rounded-3xl p-5 sm:p-9 lg:grid-cols-[1fr_auto_1.08fr] lg:gap-7">
        <Step n={1} text="Pick a draft on the home screen, or choose New project, then From a CapCut draft">
          <Home />
        </Step>
        <span aria-hidden className="hidden size-8 items-center justify-center self-start rounded-full bg-white/[0.06] text-muted lg:mt-[154px] lg:flex">
          <ChevronRight className="size-4" />
        </span>
        <Step n={2} text="It opens as a Nuzky project, and a list names anything that didn't come over">
          <Opened />
        </Step>
      </div>

      <dl className="mt-10 grid gap-x-10 gap-y-6 md:grid-cols-3">
        {facts.map(([t, d]) => (
          <div key={t} className="flex flex-col gap-1.5 border-t border-white/[0.08] pt-5">
            <dt className="text-[15px] font-semibold">{t}</dt>
            <dd className="text-[14px] leading-[1.55] text-muted">{d}</dd>
          </div>
        ))}
        <div className="flex flex-col gap-1.5 border-t border-white/[0.08] pt-5">
          <dt className="text-[15px] font-semibold">Then finish with AI</dt>
          <dd className="text-[14px] leading-[1.55] text-muted">
            Press Finish with AI and hand the rest to ChatGPT or Claude.{" "}
            <a href="#agents" className="text-fg underline decoration-white/30 underline-offset-4 transition-colors hover:decoration-fg">
              How AI editing works
            </a>
          </dd>
        </div>
      </dl>
    </section>
  );
}
