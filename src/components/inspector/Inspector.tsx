import { create } from "zustand";
import { useShallow } from "zustand/react/shallow";
import { AudioLines, Blend, Captions, Film, Image as ImageIcon, Layers, Shapes, SlidersHorizontal, Type } from "lucide-react";
import { useAgentCursor } from "../../lib/agentCursor";
import { useCover } from "../../lib/cover";
import { useGallery } from "../../lib/gallery";
import { usePlugins } from "../../lib/plugins";
import { adjustmentName } from "../../lib/effects";
import { findClip, isCaptionTrack, isFreeze, mainCuts, stemName, transitionLabel, useEditor } from "../../lib/store";
import { formatDuration, formatTime } from "../../lib/time";
import { fillsFrame, graphicInputs, graphicName, personModels } from "../../lib/graphics";
import { shapeName } from "../../lib/shapes";
import { isRecordedVoiceover } from "../../lib/soundPlace";
import { SpeechSection } from "./SpeechSection";
import type { Asset, Clip } from "../../lib/types";
import { CoverInspector } from "../cover/CoverInspector";
import { TransitionSettings } from "../panel/TransitionsTab";
import { AiLock, TabBar, TabPanel } from "../ui";
import { AnimationSection } from "./AnimationSection";
import { BackgroundSection } from "./BackgroundSection";
import { ChromaKeySection } from "./ChromaKeySection";
import { EnhanceSection } from "./EnhanceSection";
import { EyeContactSection } from "./EyeContactSection";
import { openFold } from "./folds";
import { ObjectSection } from "./ObjectSection";
import { SoundEffectSections } from "./SoundEffectSections";
import { StabilizeSection } from "./StabilizeSection";
import { BeatsSection } from "./BeatsSection";
import { EffectsSection } from "./EffectsSection";
import { InspectorHeader } from "./Header";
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
import { TransformSection } from "./TransformSection";

type TabId = "video" | "adjust" | "speed" | "animation" | "audio" | "text" | "shape" | "graphic" | "transform";
type Kind = "video" | "image" | "audio" | "text" | "caption" | "adjustment" | "shape" | "graphic";

function tabsFor(kind: Kind, hasSound: boolean, freeze: boolean, inputs: boolean, whole: boolean): { id: TabId; label: string }[] {
  if (kind === "audio") return [{ id: "audio", label: "Audio" }];
  if (kind === "adjustment") return [{ id: "adjust", label: "Adjust" }];
  if (kind === "graphic" && whole) return [{ id: "graphic", label: "Graphic" }];
  if (kind === "graphic") return [...(inputs ? [{ id: "graphic" as const, label: "Graphic" }] : []), { id: "transform", label: "Transform" }];
  if (kind === "text" || kind === "caption" || kind === "shape")
    return [
      kind === "shape" ? { id: "shape", label: "Shape" } : { id: "text", label: "Text" },
      { id: "animation", label: "Animation" },
      { id: "transform", label: "Transform" },
    ];
  const tabs: { id: TabId; label: string }[] = [
    { id: "video", label: kind === "image" ? "Image" : "Video" },
    { id: "adjust", label: "Adjust" },
  ];
  if (kind === "video" && !freeze) tabs.push({ id: "speed", label: "Speed" });
  tabs.push({ id: "animation", label: "Animation" });
  if (hasSound && !freeze) tabs.push({ id: "audio", label: "Audio" });
  return tabs;
}

const KIND_ICON = { video: Film, image: ImageIcon, audio: AudioLines, text: Type, caption: Captions, adjustment: SlidersHorizontal, shape: Shapes, graphic: Layers };

type Chosen = Partial<Record<Kind, TabId>>;
// Outside the inspector, which the AI panel replaces while it is open in its place.
const useChosen = create<Chosen>(() => ({}));

/** Shows a caption's Text tab, where its style is, the next time a caption is in the inspector. */
export const showCaptionText = () => useChosen.setState({ caption: "text" });

/** Shows a clip's Adjust tab, where its effects' settings are, the next time a video or picture is in the inspector. */
export const showAdjust = () => useChosen.setState({ video: "adjust", image: "adjust" });

/** Shows a clip's Cut out object section, the next time a video or picture is in the inspector. */
export const showObject = () => {
  useChosen.setState({ video: "video", image: "video" });
  openFold("object");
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
  const layer = adjustmentName(clip);
  const title = kind === "caption" ? "Caption" : kind === "text" ? "Text" : kind === "adjustment" ? (layer === "Adjustment" ? "Adjustment layer" : layer) : c.type === "shape" ? shapeName(c.kind) : c.type === "graphic" ? graphicName(c.scene) : [stemName(clip), asset?.name ?? "Missing media"].filter(Boolean).join(" · ");
  // A YouTube video's hidden footage stays hidden: until the clip reaches into it, times count within the part.
  const part = asset?.part;
  const within = !!part && c.type === "media" && c.sourceInUs >= part.startUs && c.sourceInUs + clip.durationUs * c.speed <= part.endUs + 1000;
  const [origin, length] = within && part ? [part.startUs, part.endUs - part.startUs] : [0, asset?.durationUs ?? 0];
  const detail =
    formatDuration(clip.durationUs) +
    (asset && asset.kind !== "image" && c.type === "media"
      ? c.reverse
        ? ` · backwards from ${c.sourceInUs + clip.durationUs * c.speed - origin >= length - 1000 ? "the end" : formatDuration(c.sourceInUs + clip.durationUs * c.speed - origin)} of ${formatDuration(length)}`
        : ` · ${freeze ? "freeze frame at" : "from"} ${formatDuration(c.sourceInUs - origin)} of ${formatDuration(length)}`
      : "");

  const person = c.type === "graphic" ? personModels(c.scene) : null;

  return (
    <>
      <InspectorHeader icon={KIND_ICON[kind]} title={title} detail={detail} tone={kind} />
      {person && (
        <AiLock>
          <PersonNeeds set={person} />
        </AiLock>
      )}
      <TabBar group="clip" label="Clip settings" className="mx-3 mb-1" tabs={tabs} value={tab} onChange={(id) => onChoose({ ...chosen, [kind]: id })} />
      {/* A tab of its own scroll, so another tab opens at its top rather than where the last one was scrolled to. */}
      <TabPanel key={tab} group="clip" id={tab} className="scroll-shown min-h-0 flex-1 overflow-y-auto">
        <AiLock>
          {(tab === "video" || tab === "transform") && <TransformSection clip={clip} asset={asset} caption={kind === "caption"} fold={tab === "video"} follow={asset?.kind === "video"} />}
          {tab === "video" && c.type === "media" && (
            <>
              {asset?.kind === "video" && <StabilizeSection clips={[clip]} fold />}
              <EnhanceSection clips={[clip]} fold />
              <ShapeSection clip={clip} content={c} />
              {asset && <MaskSection clip={clip} asset={asset} />}
              <BackgroundSection clips={[clip]} fold />
              {asset && <ObjectSection clip={clip} />}
              <ChromaKeySection clips={[clip]} fold />
              {asset?.kind === "video" && <EyeContactSection clips={[clip]} fold />}
              <MotionSection clip={clip} />
            </>
          )}
          {tab === "text" && c.type === "text" && <TextSection clip={clip} text={c.text} style={c.style} caption={kind === "caption"} />}
          {tab === "shape" && c.type === "shape" && <ShapeStyleSection clip={clip} content={c} />}
          {tab === "graphic" && <GraphicSection clipId={clip.id} inputs={inputs} />}
          {tab === "adjust" && (c.type === "media" || c.type === "adjustment") && (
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
      </TabPanel>
    </>
  );
}

function CutInspector({ clipId }: { clipId: string }) {
  const cut = useEditor(useShallow((s) => (s.snap ? mainCuts(s.snap.project).find((c) => c.clipId === clipId) : undefined)));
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
      <div className="scroll-shown min-h-0 flex-1 overflow-y-auto">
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
      {body}
    </aside>
  );
}
