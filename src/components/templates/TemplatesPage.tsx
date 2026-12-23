import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { FileUp, FolderOpen, LayoutTemplate, Pencil, Plus, Trash2 } from "lucide-react";
import { exportTemplate, importTemplate, loadTemplates, openSaveTemplate, startFromTemplate, trashTemplate, useTemplates } from "../../lib/templates";
import { projectDuration, useEditor } from "../../lib/store";
import { TRASH } from "../../lib/system";
import type { TemplateInfo } from "../../lib/types";
import { Button, Menu, type MenuEntry } from "../ui";
import { TemplateCard } from "./TemplateCard";

type MenuState = { template: TemplateInfo; at: { x: number; y: number }; keyboard: boolean; back: HTMLElement };

const BUILT_IN = "A template made by Nuzky stays as it is.";

function items(template: TemplateInfo): MenuEntry[] {
  const own = template.builtIn ? BUILT_IN : null;
  const broken = template.error ? "This file can't be opened." : null;
  return [
    { label: "Start a video", icon: <Plus size={15} />, shortcut: "Enter", run: () => startFromTemplate(template), disabled: broken },
    { label: "Save to a file…", icon: <FileUp size={15} />, run: () => void exportTemplate(template), disabled: broken },
    { label: "Rename", icon: <Pencil size={15} />, shortcut: "F2", run: () => useTemplates.setState({ renaming: template.id }), disabled: own ?? broken },
    "separator",
    { label: `Move to ${TRASH}`, icon: <Trash2 size={15} />, danger: true, run: () => void trashTemplate(template), disabled: own },
  ];
}

/** Templates as cards in one Tab stop; the arrow keys move by where they sit. */
function Grid({ templates, label }: { templates: TemplateInfo[]; label: string }) {
  const grid = useRef<HTMLDivElement>(null);
  const [focused, setFocused] = useState<string | null>(null);
  const [menu, setMenu] = useState<MenuState | null>(null);
  const tabStop = templates.some((t) => t.id === focused) ? focused : templates[0]?.id;

  const onKey = (e: KeyboardEvent<HTMLDivElement>) => {
    const cards = [...(grid.current?.querySelectorAll<HTMLElement>("[data-template]") ?? [])];
    const index = cards.indexOf(e.target as HTMLElement);
    if (index < 0) return;
    const columns = cards.filter((c) => c.offsetTop === cards[0].offsetTop).length;
    const step: Record<string, number> = { ArrowRight: index + 1, ArrowLeft: index - 1, ArrowDown: index + columns, ArrowUp: index - columns, Home: 0, End: cards.length - 1 };
    const to = cards[step[e.key] ?? -1];
    if (!to) return;
    e.preventDefault();
    to.focus();
    to.scrollIntoView({ block: "nearest" });
  };

  return (
    <>
      <div ref={grid} role="group" aria-label={label} onKeyDown={onKey} className="grid grid-cols-[repeat(auto-fill,minmax(200px,1fr))] gap-x-4 gap-y-5 [@media(max-height:720px)]:grid-cols-[repeat(auto-fill,minmax(140px,156px))]">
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
          items={items(menu.template)}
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
      <Grid templates={list ?? []} label="Templates" />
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
      <div className="flex h-16 shrink-0 items-center gap-2 pl-6 pr-4">
        <h1 className="shrink-0 text-[17px] font-semibold text-fg">Templates</h1>
        <div className="min-w-4 flex-1" />
        <Button variant="ghost" onClick={() => void importTemplate()} className="shrink-0">
          <FolderOpen size={15} /> Open a template file…
        </Button>
        <Button
          variant="primary"
          data-save-template
          disabled={!project}
          disabledReason="Open a project with something on its timeline first."
          title={project ? `Keep “${project.name}” as a template` : undefined}
          onClick={() => project && openSaveTemplate(project)}
          className="min-w-0 max-w-[320px] shrink"
        >
          <LayoutTemplate size={15} className="shrink-0" /> <span className="truncate">{project ? `Save “${project.name}” as a template…` : "Save a project as a template…"}</span>
        </Button>
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto px-6 pb-24">
        {list === null ? (
          <div aria-busy aria-label="Loading templates" className="grid grid-cols-[repeat(auto-fill,minmax(200px,1fr))] gap-x-4 gap-y-5 pt-1 [@media(max-height:720px)]:grid-cols-[repeat(auto-fill,minmax(140px,156px))]">
            {Array.from({ length: 3 }, (_, i) => (
              <div key={i} className="w-full rounded-[10px] bg-white/[.04]" style={{ aspectRatio: "4 / 5" }} />
            ))}
          </div>
        ) : (
          <div className="flex flex-col gap-7 pt-1">
            <section aria-label="Your templates">
              <h2 className={heading}>Yours</h2>
              {mine.length > 0 ? (
                <Grid templates={mine} label="Your templates" />
              ) : (
                <p className="max-w-[440px] text-[13px] text-muted">None yet. Open a finished project, then save it here as a template: the next video starts with its titles, music and cuts and waits for new shots.</p>
              )}
            </section>
            <section aria-label="Templates made by Nuzky">
              <h2 className={heading}>Made by Nuzky</h2>
              <Grid templates={nuzky} label="Templates made by Nuzky" />
            </section>
          </div>
        )}
      </div>
    </>
  );
}
