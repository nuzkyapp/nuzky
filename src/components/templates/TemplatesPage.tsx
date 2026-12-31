import { CAPSULE, CARD_GRID, PageHeader } from "../home/PageHeader";
import { CARD_BOX } from "../home/ProjectCard";
import { useEffect, useState } from "react";
import { FileUp, FolderOpen, LayoutTemplate, Pencil, Plus, Trash2, Users } from "lucide-react";
import { exportTemplate, importTemplate, loadTemplates, openSaveTemplate, startFromTemplate, trashTemplate, useTemplates } from "../../lib/templates";
import { projectDuration, useEditor } from "../../lib/store";
import { TRASH } from "../../lib/system";
import { useTeamHome } from "../../lib/teamHome";
import { useTeams } from "../../lib/teams";
import type { Team, TemplateInfo } from "../../lib/types";
import { Button, Menu, gridKeys, type MenuEntry } from "../ui";
import { TemplateCard } from "./TemplateCard";

type MenuState = { template: TemplateInfo; at: { x: number; y: number }; keyboard: boolean; back: HTMLElement };

const BUILT_IN = "A template made by Nuzky stays as it is.";

function items(template: TemplateInfo, teams: Team[]): MenuEntry[] {
  const own = template.builtIn ? BUILT_IN : null;
  const share = teams.map((team) => ({ label: teams.length > 1 ? team.name : `Share with ${team.name}…`, run: () => useTeamHome.setState({ sharing: { team: team.id, ids: [template.id], all: 1 } }) }));
  const broken = template.error ? "This file can't be opened." : null;
  return [
    { label: "Start a video", icon: <Plus size={15} />, keys: "Enter", run: () => startFromTemplate(template), disabled: broken },
    { label: "Save to a file…", icon: <FileUp size={15} />, run: () => void exportTemplate(template), disabled: broken },
    ...(share.length > 1 ? [{ label: "Share with a team", icon: <Users size={15} />, submenu: share, disabled: own ?? broken }] : share.map((entry) => ({ ...entry, icon: <Users size={15} />, disabled: own ?? broken }))),
    { label: "Rename", icon: <Pencil size={15} />, keys: "F2", run: () => useTemplates.setState({ renaming: template.id }), disabled: own ?? broken },
    "separator",
    { label: `Move to ${TRASH}`, icon: <Trash2 size={15} />, danger: true, run: () => void trashTemplate(template), disabled: own },
  ];
}

/** Templates as cards in one Tab stop; the arrow keys move by where they sit. */
export function TemplateGrid({ templates, label }: { templates: TemplateInfo[]; label: string }) {
  const [focused, setFocused] = useState<string | null>(null);
  const [menu, setMenu] = useState<MenuState | null>(null);
  const views = useTeams((s) => s.view?.teams);
  const shown = useTeams((s) => s.shown);
  // While the home screen shows a team, its own is the one meant.
  const teams = (views ?? []).filter(({ team, sync }) => sync.state !== "blocked" && (!shown || team.id === shown)).map(({ team }) => team);
  const tabStop = templates.some((t) => t.id === focused) ? focused : templates[0]?.id;

  return (
    <>
      <div role="group" aria-label={label} onKeyDown={gridKeys("[data-template]")} className={CARD_GRID}>
        {templates.map((t) => (
          <TemplateCard
            key={t.id}
            template={t}
            focusable={t.id === tabStop}
            menuOpen={menu?.template.id === t.id}
            onFocus={() => setFocused(t.id)}
            onMenu={(at, keyboard, back) => setMenu({ template: t, at, keyboard, back })}
          />
        ))}
      </div>
      {menu && (
        <Menu
          items={items(menu.template, teams)}
          at={menu.at}
          label={menu.template.name}
          keyboard={menu.keyboard}
          onClose={(chose) => {
            const back = menu.back;
            setMenu(null);
            if (!chose) back.focus();
          }}
        />
      )}
    </>
  );
}

const heading = "mb-3 text-[13px] font-semibold text-fg";

/** The templates on the first start, where there is no project yet. */
export function TemplatesSection({ title, className = "" }: { title: string; className?: string }) {
  const list = useTemplates((s) => s.list);
  useEffect(() => void loadTemplates(), []);
  return (
    <section aria-label="Templates" hidden={!list?.length} className={className}>
      <h2 className={heading}>{title}</h2>
      <TemplateGrid templates={list ?? []} label="Templates" />
    </section>
  );
}

/** Every template: the user's own, then those made by Nuzky. */
export function TemplatesPage() {
  const list = useTemplates((s) => s.list);
  const snap = useEditor((s) => s.snap);
  useEffect(() => {
    void loadTemplates();
    // A font or a filter may have been installed, or an agent may have saved a template, while Nuzky was in the background.
    const onFocus = () => void loadTemplates();
    window.addEventListener("focus", onFocus);
    return () => window.removeEventListener("focus", onFocus);
  }, []);
  const mine = list?.filter((t) => !t.builtIn) ?? [];
  const nuzky = list?.filter((t) => t.builtIn) ?? [];
  const project = snap && projectDuration(snap.project) > 0 ? { path: snap.path, name: snap.project.name } : null;

  return (
    <>
      <PageHeader title="Templates">
        <button type="button" onClick={() => void importTemplate()} className={`${CAPSULE} shrink-0 px-3.5`}>
          <FolderOpen size={15} className="text-muted" /> Open a template file…
        </button>
        <Button
          variant="primary"
          pill
          data-save-template
          disabled={!project}
          disabledReason="Open a project with something on its timeline first."
          title={project ? `Keep “${project.name}” as a template` : undefined}
          onClick={() => project && openSaveTemplate(project)}
          className="h-[34px] max-w-[320px] min-w-0 shrink gap-[7px]"
        >
          <LayoutTemplate size={15} className="shrink-0" /> <span className="truncate">{project ? `Save “${project.name}” as a template…` : "Save a project as a template…"}</span>
        </Button>
      </PageHeader>
      <div className="toast-room min-h-0 flex-1 overflow-y-auto pr-10 pb-24 pl-8">
        {list === null ? (
          <div aria-busy aria-label="Loading templates" className={`${CARD_GRID} pt-1`}>
            {Array.from({ length: 3 }, (_, i) => (
              <div key={i} className="w-full rounded-[10px] bg-white/[.04]" style={{ aspectRatio: CARD_BOX }} />
            ))}
          </div>
        ) : (
          <div className="flex flex-col gap-7 pt-1">
            <section aria-label="Your templates">
              <h2 className={heading}>Yours</h2>
              {mine.length > 0 ? (
                <TemplateGrid templates={mine} label="Your templates" />
              ) : (
                <p className="max-w-[440px] text-[13px] text-muted">None yet. Save a finished project here, and your next video starts with its titles, music and cuts.</p>
              )}
            </section>
            <section aria-label="Templates made by Nuzky">
              <h2 className={heading}>Made by Nuzky</h2>
              <TemplateGrid templates={nuzky} label="Templates made by Nuzky" />
            </section>
          </div>
        )}
      </div>
    </>
  );
}
