import { useEffect } from "react";
import { create } from "zustand";
import { useShallow } from "zustand/react/shallow";
import { AudioLines, Blend, Captions, Film, Image as ImageIcon, Layers, RotateCcw, Shapes, SlidersHorizontal, Type } from "lucide-react";
import { useAgentCursor } from "../../lib/agentCursor";
import { useCover } from "../../lib/cover";
import { useGallery } from "../../lib/gallery";
import { usePlugins } from "../../lib/plugins";
import { findClip, isCaptionTrack, isFreeze, mainCuts, stemName, transitionLabel, useAiLocked, useEditor } from "../../lib/store";
import { adjustmentName } from "../../lib/effects";
import { formatTime } from "../../lib/time";
import { fillsFrame, graphicInputs, graphicName, personModels } from "../../lib/graphics";
import { shapeName } from "../../lib/shapes";
import { isRecordedVoiceover } from "../../lib/soundPlace";
import { SpeechSection } from "./SpeechSection";
import type { Asset, Clip } from "../../lib/types";
import { CoverInspector } from "../cover/CoverInspector";
import { resolutionName } from "../../lib/exportOptions";
import { TransitionSettings } from "../panel/TransitionsTab";
import { AiLock, IconButton, InspectorLook, TabBar, TabPanel } from "../ui";
import { AnimationSection } from "./AnimationSection";
import { BackgroundSection } from "./BackgroundSection";
import { ChromaKeySection } from "./ChromaKeySection";
import { EnhanceSection } from "./EnhanceSection";
import { EyeContactSection } from "./EyeContactSection";
import { ObjectSection } from "./ObjectSection";
import { SoundEffectSections } from "./SoundEffectSections";
import { StabilizeSection } from "./StabilizeSection";
import { BeatsSection } from "./BeatsSection";
import { EffectsSection } from "./EffectsSection";
import { BODY, InspectorHeader } from "./Header";
import { MoreFold, openMore, useMoreOpen } from "./More";
import { openFold } from "./folds";
import { AdjustSection, AudioSection, ColorSection, SpeedSection, VoiceSection } from "./MediaSections";
import { GraphicSection, PersonNeeds } from "./GraphicSection";
import { MaskSection } from "./MaskSection";
import { MotionSection } from "./MotionSection";
import { MultiInspector } from "./MultiInspector";
import { GalleryInspector } from "./GalleryInspector";
import { PluginInspector } from "./PluginInspector";
import { ProjectSection } from "./ProjectSection";
import { ShapeSection } from "./ShapeSection";
import { ShapeStyleSection } from "./ShapeStyleSection";
import { TextSection } from "./TextSection";
import { TransformSection, resetTransform } from "./TransformSection";

type TabId = "video" | "color" | "speed" | "animation" | "audio" | "text" | "shape" | "graphic" | "transform";
type Kind = "video" | "image" | "audio" | "text" | "caption" | "adjustment" | "shape" | "graphic";

function tabsFor(kind: Kind, hasSound: boolean, freeze: boolean, inputs: boolean, whole: boolean): { id: TabId; label: string }[] {
  if (kind === "audio") return [{ id: "audio", label: "Audio" }];
  if (kind === "adjustment") return [{ id: "color", label: "Color" }];
  if (kind === "graphic" && whole) return [{ id: "graphic", label: "Graphic" }];
  if (kind === "graphic") return [...(inputs ? [{ id: "graphic" as const, label: "Graphic" }] : []), { id: "transform", label: "Transform" }];
  if (kind === "text" || kind === "caption" || kind === "shape")
    return [
      kind === "shape" ? { id: "shape", label: "Shape" } : { id: "text", label: "Text" },
      { id: "animation", label: "Animation" },
      { id: "transform", label: "Transform" },
    ];
  if (kind === "image") return [{ id: "video", label: "Image" }, { id: "color", label: "Color" }];
  return [
    { id: "video", label: "Video" },
    ...(hasSound && !freeze ? [{ id: "audio" as const, label: "Audio" }] : []),
    ...(freeze ? [] : [{ id: "speed" as const, label: "Speed" }]),
    { id: "color", label: "Color" },
  ];
}

const KIND_ICON = { video: Film, image: ImageIcon, audio: AudioLines, text: Type, caption: Captions, adjustment: SlidersHorizontal, shape: Shapes, graphic: Layers };
const KIND_NAME = { video: "Video", image: "Image", audio: "Audio", text: "Title", caption: "Caption", adjustment: "Adjustment layer", shape: "Shape", graphic: "Graphic" };

const rate = (fps: number) => `${Math.round(fps * 100) / 100} fps`;

type Chosen = Partial<Record<Kind, TabId>>;
// Outside the inspector, which the AI panel replaces while it is open in its place.
const useChosen = create<Chosen>(() => ({}));

/** Shows a caption's Text tab, where its style is, the next time a caption is in the inspector. */
export const showCaptionText = () => useChosen.setState({ caption: "text" });

/** Shows a clip's Color tab, where its effects' settings are, the next time a video or picture is in the inspector. */
export const showAdjust = () => useChosen.setState({ video: "color", image: "color" });

/** Shows a clip's Cut out object section, the next time a video or picture is in the inspector. */
export const showObject = () => {
  useChosen.setState({ video: "video", image: "video" });
  openFold("object");
  openMore("video");
  openMore("image");
  // Its place is below the other sections, out of sight in a low window.
  requestAnimationFrame(() => document.querySelector("[data-object-section]")?.scrollIntoView({ block: "nearest" }));
};

function ClipInspector({ clip, kind, asset, music, chosen, onChoose }: { clip: Clip; kind: Kind; asset?: Asset; /** A song on a music track, which the video can be cut to. */ music: boolean; chosen: Chosen; onChoose: (c: Chosen) => void }) {
  const c = clip.content;
  const hasSound = kind === "video" && !!asset?.hasAudio;
  const freeze = isFreeze(clip);
  const inputs = c.type === "graphic" ? graphicInputs(c) : [];
  const tabs = tabsFor(kind, hasSound, freeze, inputs.length > 0, c.type === "graphic" && fillsFrame(c.scene));
  const tab = tabs.find((t) => t.id === chosen[kind])?.id ?? tabs[0].id;
  const words = c.type === "text" ? c.text.trim().split("\n")[0].trim() : "";
  const layer = adjustmentName(clip);
  const named = () =>
    kind === "adjustment"
      ? layer === "Adjustment"
        ? KIND_NAME[kind]
        : layer
      : kind === "text" || kind === "caption"
        ? KIND_NAME[kind]
        : c.type === "shape"
          ? shapeName(c.kind)
          : c.type === "graphic"
            ? graphicName(c.scene)
            : [stemName(clip), asset?.name ?? "Missing media"].filter(Boolean).join(" · ");
  const title = words || named();
  // A YouTube video's hidden footage stays hidden: until the clip reaches into it, times count within the part.
  const part = asset?.part;
  const within = !!part && c.type === "media" && c.sourceInUs >= part.startUs && c.sourceInUs + clip.durationUs * c.speed <= part.endUs + 1000;
  const [origin, length] = within && part ? [part.startUs, part.endUs - part.startUs] : [0, asset?.durationUs ?? 0];
  const source =
    asset && asset.kind !== "image" && c.type === "media"
      ? c.reverse
        ? `backwards from ${c.sourceInUs + clip.durationUs * c.speed - origin >= length - 1000 ? "the end" : formatTime(c.sourceInUs + clip.durationUs * c.speed - origin)} of ${formatTime(length)}`
        : `${freeze ? "freeze frame at" : "from"} ${formatTime(c.sourceInUs - origin)} of ${formatTime(length)}`
      : null;
  const picture = asset && asset.kind !== "audio" && asset.width > 0 ? (asset.kind === "video" ? resolutionName(Math.min(asset.width, asset.height)) : `${asset.width} × ${asset.height}`) : null;
  const format = [picture, asset?.kind === "video" && asset.fps > 0 && rate(asset.fps)];
  const note = c.type === "media" ? (c.reverse ? "backwards" : freeze ? "freeze frame" : null) : null;
  const lead = [KIND_NAME[kind] !== title && KIND_NAME[kind], formatTime(clip.durationUs)];
  const detail = [...lead, ...(note ? [note] : format)].filter(Boolean).join(" · ");
  const more = [...lead, ...(note ? [source, ...format] : [...format, source])].filter(Boolean).join(" · ");
  const pictureId = asset && asset.kind !== "audio" ? asset.id : null;
  const thumb = useEditor((s) => (pictureId ? (s.thumbs[pictureId] ?? null) : undefined));
  useEffect(() => {
    if (pictureId) useEditor.getState().loadThumb(pictureId);
  }, [pictureId]);
  const locked = useAiLocked();
  const moreOpen = useMoreOpen((s) => !!s[kind]);
  const media = tab === "video" && c.type === "media";
  const crop = () => {
    openFold("shape");
    openMore(kind);
    requestAnimationFrame(() => {
      const fold = [...document.querySelectorAll<HTMLElement>("aside[aria-label=Inspector] section h3")].find((h) => h.textContent === "Crop and shape")?.closest("button");
      fold?.scrollIntoView({ block: "nearest" });
      fold?.focus({ preventScroll: true });
    });
  };
  const moreSummary = ["Crop", "mask", "background", "motion", "animation", "cut out", "green screen", ...(asset?.kind === "video" ? ["stabilize", "enhance", "eye contact"] : ["enhance"])];
  const moves = kind !== "audio" && kind !== "adjustment";
  const keyed = clip.keyframes.length > 0;
  const body = (
    <AiLock>
      {(tab === "video" || tab === "transform") && (
        <TransformSection clip={clip} asset={asset} caption={kind === "caption"} fold={tab === "video"} follow={asset?.kind === "video"} onCrop={media ? crop : undefined} />
      )}
      {media && (
        <MoreFold title="More" summary={moreSummary} open={moreOpen} onToggle={() => useMoreOpen.setState({ [kind]: !moreOpen })}>
          {asset?.kind === "video" && <StabilizeSection clips={[clip]} fold />}
          <EnhanceSection clips={[clip]} fold />
          <ShapeSection clip={clip} content={c} />
          {asset && <MaskSection clip={clip} asset={asset} />}
          <BackgroundSection clips={[clip]} fold />
          {asset && <ObjectSection clip={clip} />}
          <ChromaKeySection clips={[clip]} fold />
          {asset?.kind === "video" && <EyeContactSection clips={[clip]} fold />}
          <MotionSection clip={clip} />
          <AnimationSection clip={clip} fold />
        </MoreFold>
      )}
      {tab === "text" && c.type === "text" && <TextSection clip={clip} text={c.text} style={c.style} caption={kind === "caption"} />}
      {tab === "shape" && c.type === "shape" && <ShapeStyleSection clip={clip} content={c} />}
      {tab === "graphic" && <GraphicSection clipId={clip.id} inputs={inputs} />}
      {tab === "color" && (c.type === "media" || c.type === "adjustment") && (
        <>
          <ColorSection clip={clip} content={c} />
          <AdjustSection clip={clip} content={c} />
          <EffectsSection clip={clip} />
        </>
      )}
      {tab === "speed" && c.type === "media" && <SpeedSection clip={clip} content={c} asset={asset} />}
      {tab === "animation" && <AnimationSection clip={clip} />}
      {tab === "audio" && c.type === "media" && (
        <>
          {asset?.speech && <SpeechSection clipId={clip.id} speech={asset.speech} />}
          <AudioSection clip={clip} content={c} />
          {music && asset && <BeatsSection clip={clip} asset={asset} />}
          {c.stem !== "background" && <VoiceSection clips={[clip]} coalesce={clip.id} />}
          <SoundEffectSections clips={[clip]} coalesce={clip.id} />
          {kind === "audio" && <SpeedSection clip={clip} content={c} asset={asset} />}
        </>
      )}
    </AiLock>
  );

  const person = c.type === "graphic" ? personModels(c.scene) : null;

  return (
    <>
      <InspectorHeader
        icon={KIND_ICON[kind]}
        title={title}
        detail={detail}
        more={more}
        picture={thumb}
        actions={
          moves && (
            <AiLock>
              <IconButton label={keyed ? "Reset transform and remove keyframes" : "Reset transform"} className="size-7 rounded-md" quiet onClick={() => void resetTransform(clip.id)}>
                <RotateCcw size={16} />
              </IconButton>
            </AiLock>
          )
        }
      />
      {person && (
        <AiLock>
          <PersonNeeds set={person} />
        </AiLock>
      )}
      <div data-ai-dim={locked || undefined} className="flex min-h-0 flex-1 flex-col">
        {tabs.length > 1 ? (
          <>
            <TabBar group="clip" label="Clip settings" className="mx-2.5 mt-2.5" large tabs={tabs} value={tab} onChange={(id) => onChoose({ ...chosen, [kind]: id })} />
            <TabPanel key={tab} group="clip" id={tab} className={BODY}>
              {body}
            </TabPanel>
          </>
        ) : (
          <div className={BODY}>{body}</div>
        )}
      </div>
    </>
  );
}

function CutInspector({ clipId }: { clipId: string }) {
  const cut = useEditor(useShallow((s) => (s.snap ? mainCuts(s.snap.project).find((c) => c.clipId === clipId) : undefined)));
  const locked = useAiLocked();
  if (!cut) return null;
  const t = cut.transition;
  return (
    <>
      {/* The icon says what is selected, like for clips; a kind icon such as Slide left's arrow would read as "back". */}
      <InspectorHeader
        icon={Blend}
        title={t ? transitionLabel(t) : "Cut"}
        detail={`${t ? "Transition · " : ""}cut at ${formatTime(cut.atUs)}`}
      />
      <div data-ai-dim={locked || undefined} className={BODY}>
        <AiLock>
          <TransitionSettings cut={cut} />
        </AiLock>
      </div>
    </>
  );
}

export function Inspector({ width }: { width: number }) {
  const project = useEditor((s) => s.snap?.project);
  // While an agent works, the clip its pointer clicked shows here; the selection stays the user's.
  const pointed = useAgentCursor((s) => s.inspected);
  const own = useEditor((s) => s.selection);
  const selection = pointed ? [pointed] : own;
  const cut = useEditor((s) => (pointed ? null : s.cut));
  const cover = useCover((s) => s.open);
  const plugin = usePlugins((s) => s.list?.find((p) => p.id === s.open));
  const shared = useGallery((s) => s.list?.find((p) => p.id === s.open));
  // Remembered per clip kind, so picking another clip keeps the tab you were on, like CapCut.
  const chosen = useChosen();
  const found = project && selection.length === 1 ? findClip(project, selection[0]) : null;

  let body;
  if (!project) body = null;
  else if (cover) body = <CoverInspector format={cover} />;
  // Clips stay selectable while it shows, so a plugin can work on the selected ones.
  else if (plugin) body = <PluginInspector key={plugin.id} plugin={plugin} />;
  else if (shared) body = <GalleryInspector key={shared.id} plugin={shared} />;
  else if (cut) body = <CutInspector clipId={cut} />;
  else if (selection.length > 1)
    body = (
      <AiLock>
        <MultiInspector ids={selection} />
      </AiLock>
    );
  else if (!found) body = <ProjectSection />;
  else {
    const { clip, track } = found;
    const c = clip.content;
    const asset = c.type === "media" ? project.assets.find((a) => a.id === c.assetId) : undefined;
    const kind: Kind =
      c.type === "text" ? (isCaptionTrack(track) ? "caption" : "text") : c.type === "adjustment" || c.type === "shape" || c.type === "graphic" ? c.type : track.kind === "audio" ? "audio" : (asset?.kind ?? "video");
    const music = kind === "audio" && track.keepInPlace && !!asset?.hasAudio && !isRecordedVoiceover(asset);
    body = <ClipInspector key={clip.id} clip={clip} kind={kind} asset={asset} music={music} chosen={chosen} onChoose={useChosen.setState} />;
  }

  return (
    <aside className="pane flex shrink-0 flex-col overflow-hidden" style={{ width }} aria-label="Inspector" data-dock-slot="inspector">
      <InspectorLook value={!plugin && !shared}>{body}</InspectorLook>
    </aside>
  );
}
