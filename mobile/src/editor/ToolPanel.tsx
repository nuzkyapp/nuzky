import type { ReactNode } from 'react';

import { LockNote, PanelFrame, PanelHead } from './parts';
import { useLock } from './state';

/** A panel with its head and, while the AI edits, why editing is off. A `dock` panel takes the dock's place; the
 * others sit above the item toolbar. */
export function ToolPanel({
  title,
  detail,
  mono,
  right,
  done = true,
  dock,
  children,
  onClose,
}: {
  title: string;
  detail?: string;
  mono?: boolean;
  right?: ReactNode;
  done?: boolean;
  dock?: boolean;
  children: ReactNode;
  onClose?: () => void;
}) {
  const lock = useLock();
  return (
    <PanelFrame above={!dock}>
      <PanelHead title={title} detail={detail} mono={mono} right={right} done={done} onClose={onClose} />
      <LockNote reason={lock} />
      {children}
    </PanelFrame>
  );
}
