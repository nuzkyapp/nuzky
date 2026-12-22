import { useEffect, useEffectEvent, useRef, useState } from 'react';

import type { CoverView, Thumbnail, ThumbnailFormat } from '../../../../src/lib/types';
import { message, result, runJob, sessionEpoch, useEngine } from '../../engine';
import { say } from '../../Messages';
import { getVision, refreshVision, useModels } from '../../models';
import { onCellular } from '../../settings';
import { useLock } from '../state';
import { useCover } from './state';

/** A cover as the engine drew it, and which cover that was, as JSON. */
export type Drawn = CoverView & { path: string; of: string; format: ThumbnailFormat };

/** How wide a cover is drawn for the editor, in pixels: as many as a phone's screen shows of it. */
const WIDTHS = { cover_9x16: 720, youtube_16x9: 960 };

/** Draws `cover` as it exports, one picture at a time; of the changes made meanwhile only the last one follows. `again`
 * draws the same cover anew when it changes, as once its person is cut out. */
export function useDrawnCover(cover: Thumbnail, again: number) {
  const revision = useEngine((s) => s.snapshot?.revision);
  const [drawn, setDrawn] = useState<Drawn | null>(null);
  const [error, setError] = useState<string | null>(null);
  const wanted = useRef<string | null>(null);
  const busy = useRef(false);
  const shown = useRef(true);
  const key = JSON.stringify(cover);
  const draw = useEffectEvent(async () => {
    if (busy.current) return;
    busy.current = true;
    while (wanted.current && shown.current) {
      const of: string = wanted.current;
      const thumbnail: Thumbnail = JSON.parse(of);
      wanted.current = null;
      const epoch = sessionEpoch();
      const why = await result<CoverView & { path: string }>('cover', { thumbnail, width: WIDTHS[thumbnail.format], epoch }).then(
        (view) => {
          if (shown.current && epoch === sessionEpoch()) setDrawn({ ...view, of, format: thumbnail.format });
          return null;
        },
        (e) => coverError(e, thumbnail),
      );
      if (shown.current && epoch === sessionEpoch()) setError(why);
    }
    busy.current = false;
  });
  useEffect(() => {
    shown.current = true;
    return () => {
      shown.current = false;
    };
  }, []);
  useEffect(() => {
    wanted.current = key;
    draw();
  }, [key, revision, again]);
  return { drawn, error, key };
}

/** Why a cover cannot be drawn, with what to do; a missing image on it can also be taken off. */
function coverError(e: unknown, cover: Thumbnail) {
  const name = /MEDIA_MISSING: (.+)$/.exec(String(e))?.[1].split('/').pop();
  const assets = useEngine.getState().snapshot?.project.assets;
  const onCover = !!name && cover.overlays?.some((o) => assets?.find((a) => a.id === o.assetId)?.name === name);
  return onCover ? `${name} is missing. Find it again in Add media, or take the image off the cover.` : message(e);
}

/** The frame stays this long before the person is cut out of it, so a finger going through the video starts nothing. */
const SETTLED_MS = 500;

/**
 * Cuts the person out of the cover `drawn` once it needs them, then runs `onCut`: by itself when the models are on the
 * phone or the user turned something on that needs them, else when `cutOut` is called.
 */
export function useCutOut(drawn: Drawn | null, onCut: () => void) {
  const lock = useLock();
  const person = useCover((s) => s.person);
  const lacks = useModels((s) => s.vision?.mask.missing);
  const [failed, setFailed] = useState<{ source: string; why: string } | null>(null);
  const [tried, setTried] = useState<string[]>([]);
  const [working, setWorking] = useState(false);
  const busy = useRef(false);
  /** Said once, as every frame of a video without people would say it again. */
  const told = useRef(false);
  const missing = !!drawn?.maskMissing;
  const source = drawn?.source;

  useEffect(() => {
    refreshVision().catch(() => {});
  }, []);

  const cutOut = async () => {
    if (!drawn || busy.current) return;
    const { timeUs, image }: Thumbnail = JSON.parse(drawn.of);
    const { source } = drawn;
    const epoch = sessionEpoch();
    busy.current = true;
    setWorking(true);
    setTried((all) => [...all, source]);
    setFailed(null);
    try {
      if (!(await getVision('mask', await onCellular())) || epoch !== sessionEpoch()) return;
      const { error, cancelled, result: cut } = await runJob('coverMask', { timeUs, image, epoch });
      if (error && !cancelled) throw new Error(error);
      if (error) return;
      onCut();
      if (cut.person || told.current) return;
      told.current = true;
      say(
        cut.found
          ? 'No face was found in this picture, so what stands out in it is cut out.'
          : 'Nothing stands out in this picture, so nothing is cut out.',
      );
    } catch (e) {
      setFailed({ source, why: message(e) });
    } finally {
      busy.current = false;
      setWorking(false);
    }
  };
  const latest = useRef(cutOut);
  latest.current = cutOut;
  const soon = missing && !working && !lock && (lacks === 0 || (!!lacks && person)) && !tried.includes(source ?? '');
  useEffect(() => {
    if (!soon) return;
    const timer = setTimeout(() => latest.current(), SETTLED_MS);
    return () => clearTimeout(timer);
  }, [soon, source]);

  return { cutOut, missing: missing && !soon, lacks: lacks ?? 0, failed: failed?.source === source ? (failed?.why ?? null) : null };
}
