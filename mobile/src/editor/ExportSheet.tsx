import { useState } from 'react';

import type { Project } from '../types';
import { useBack } from '../useBack';
import { closeExport, useExporting, type What } from './export/exporting';
import { RecapExport } from './export/Recap';
import { TimelineExport } from './export/Timeline';
import { SoundExport, VideoExport, formatOf, type PageId } from './export/Video';

export { formatOf as format };

/** The export screen, over the editor: what goes out, its settings and the button that makes it. */
export function ExportSheet({ project }: { project: Project }) {
  const what = useExporting((s) => s.what);
  const [opened, setOpened] = useState<{ what: What; page: PageId }>({ what, page: null });
  const page = opened.what === what ? opened.page : null;
  const setPage = (page: PageId) => setOpened({ what, page });
  useBack(() => {
    const { busy, stopped } = useExporting.getState();
    if (stopped) useExporting.setState({ stopped: null });
    else if (busy) return true;
    else if (page) setPage(null);
    else closeExport();
    return true;
  });
  if (what === 'recap') return <RecapExport project={project} />;
  if (what === 'timeline') return <TimelineExport project={project} />;
  const Kind = what === 'audio' ? SoundExport : VideoExport;
  return <Kind project={project} page={page} setPage={setPage} />;
}
