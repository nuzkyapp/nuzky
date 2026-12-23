import { useEffect } from "react";
import { PenLine } from "lucide-react";
import { editSpeech, loadVoices, useReadAloud } from "../../lib/readAloud";
import type { Speech } from "../../lib/types";
import { Button, Section } from "../ui";

/** What a clip read aloud says and whose voice says it, changed in the voiceover panel. */
export function SpeechSection({ clipId, speech }: { clipId: string; speech: Speech }) {
  const voices = useReadAloud((s) => s.voices);
  const voice = voices?.find((v) => v.id === speech.voice);
  useEffect(() => {
    if (!voices) void loadVoices();
  }, [voices]);
  return (
    <Section title="Speech">
      <p className="line-clamp-4 text-[13px] leading-[18px] text-fg">{speech.text}</p>
      {voice && (
        <p className="text-[12px] leading-4 text-muted">
          {voice.name} · {voice.speaks}
        </p>
      )}
      {speech.voice.startsWith("own-") && <p className="text-[12px] leading-4 text-fg">A computer voice, not a person speaking. Say so where you publish it.</p>}
      <Button className="w-full" onClick={() => void editSpeech(clipId)} data-edit-speech>
        <PenLine size={14} /> Change text or voice…
      </Button>
    </Section>
  );
}
