import { pickFiles, pickSavePath } from "./pick";
import { create } from "zustand";
import { api, errorText, plainError } from "./api";
import { newProjectFromTemplate, showHome, useLibrary } from "./library";
import { inShownTeam, openTeamHome, teamOf, useTeams } from "./teams";
import { useTeamHome } from "./teamHome";
import { openAi } from "./plugins";
import { emptyShots, planFill } from "./shots";
import { silentSong } from "./songs";
import { undoAction, useEditor, toast, showError as failed } from "./store";
import { TRASH } from "./system";
import type { EmptyClip, TemplateInfo, TemplatePictures } from "./types";

// Templates: finished projects kept as their format (docs/INTERACTION.md, Templates). A template also carries the rules
// of a video the project was cut like, which lib/template.ts measures.

export const TEMPLATE_EXTENSION = "nuzkytemplate";
/** What Fill with AI puts in the AI panel's field; the guide's template topic tells the agent how. */
export const FILL_WITH_AI = "Fill the empty shots of this template with the best moments of my videos and put the cuts on the beat of the music.";

interface TemplatesState {
  /** null until read; the user's own first. */
  list: TemplateInfo[] | null;
  /** Card pictures by template id, with the version of the template they show; `url` null for one that cannot be drawn. */
  posters: Record<string, { version: number } & TemplatePictures>;
  /** The template a project is being made of. */
  opening: string | null;
  /** Its card's name is being typed. */
  renaming: string | null;
  /** The project Save as template is about. */
  saving: { path: string; name: string } | null;
}

export const useTemplates = create<TemplatesState>(() => ({ list: null, posters: {}, opening: null, renaming: null, saving: null }));

export async function loadTemplates() {
  try {
    useTemplates.setState({ list: await api.listTemplates() });
  } catch (e) {
    useTemplates.setState((s) => ({ list: s.list ?? [] }));
    failed(e);
  }
}

const loading = new Set<string>();

/** Asks for the card's picture once per version of the template. */
export function loadPoster({ id, modifiedMs }: Pick<TemplateInfo, "id" | "modifiedMs">) {
  const key = `${id}:${modifiedMs}`;
  if (useTemplates.getState().posters[id]?.version === modifiedMs || loading.has(key)) return;
  loading.add(key);
  api
    .templatePictures(id)
    .catch(() => ({ urls: [], drawn: false }))
    .then((pictures) => useTemplates.setState((s) => ({ posters: { ...s.posters, [id]: { version: modifiedMs, ...pictures } } })))
    .finally(() => loading.delete(key));
}

/** The templates page, or while the home screen shows a team the templates of that team. */
export function showTemplates() {
  const team = useTeams.getState().shown;
  if (team) return openTeamHome(team, "templates");
  useLibrary.setState({ page: "templates", selection: [] });
  showHome();
}

/** Says what this computer lacks for the project just opened from the template, but not of songs that came with it. */
export function tellLacking({ missing, songs }: TemplateInfo) {
  const silent = useEditor.getState().snap?.project.assets.map(silentSong) ?? [];
  const came = songs.filter((song) => !silent.includes(song.videoId)).map((song) => `The song “${song.title}”`);
  const lines = missing.filter((line) => !came.some((start) => line.startsWith(start)));
  if (lines.length > 0) toast({ kind: "warning", text: lines.join(" ") });
}

let startedAt = 0;

/** A new project of the template, its shots empty and listed in Media; what this computer lacks is said once it is open. */
export function startFromTemplate(template: TemplateInfo) {
  if (template.error) return toast({ kind: "error", text: plainError(template.error) });
  // A double click is one project.
  if (useTemplates.getState().opening || Date.now() - startedAt < 1000) return;
  startedAt = Date.now();
  newProjectFromTemplate(
    template.name,
    async () => {
      useTemplates.setState({ opening: template.id });
      try {
        return await api.newProjectFromTemplate(template.id, inShownTeam());
      } finally {
        useTemplates.setState({ opening: null });
      }
    },
    () => {
      useEditor.setState({ panelTab: "media" });
      // The moment of the card's picture (`poster_time` in the library), so the template's title shows at once.
      useEditor.getState().seek(Math.min(template.durationUs / 10, 1_500_000));
      tellLacking(template);
    },
  );
}

/** Adds a template from a file and shows it. */
export async function importTemplate(path?: string) {
  const picked = path ?? (await pickFiles({ multiple: false, title: "Open a template", filters: [{ name: "Nuzky template", extensions: [TEMPLATE_EXTENSION] }] }));
  if (typeof picked !== "string") return;
  try {
    const added = await api.importTemplate(picked);
    await loadTemplates();
    showTemplates();
    const text = `Added the template “${added.name}”.`;
    toast(added.missing.length > 0 ? { kind: "warning", text: `${text} ${added.missing.join(" ")}` } : { kind: "success", text });
    focusCard(added.id);
  } catch (e) {
    failed(e);
  }
}

export async function exportTemplate({ id, name }: TemplateInfo) {
  const file = name.replace(/[\\/:*?"<>|]+/g, "-").trim() || "Template";
  const path = await pickSavePath({ title: "Save the template to a file", defaultPath: `${file}.${TEMPLATE_EXTENSION}`, filters: [{ name: "Nuzky template", extensions: [TEMPLATE_EXTENSION] }] });
  if (!path) return;
  try {
    await api.exportTemplate(id, path);
    toast({ kind: "success", text: `Saved “${name}” to a file. Open it in Nuzky on another computer.` });
  } catch (e) {
    failed(e);
  }
}

export async function renameTemplate({ id, name: was }: TemplateInfo, name: string) {
  if (!name.trim() || name.trim() === was) return;
  await api.renameTemplate(id, name.trim()).catch(failed);
  await loadTemplates();
}

export async function trashTemplate({ id, name }: TemplateInfo) {
  try {
    await api.trashTemplate(id);
    toast({ kind: "info", text: `Moved the template “${name}” to the ${TRASH}. Projects made from it stay.` });
  } catch (e) {
    failed(e);
  }
  await loadTemplates();
}

/** Focus follows a card asked for, once it is drawn. */
export function focusCard(id: string) {
  requestAnimationFrame(() => {
    const card = document.querySelector<HTMLElement>(`[data-template="${CSS.escape(id)}"]`);
    card?.focus();
    card?.scrollIntoView({ block: "nearest" });
  });
}

// --- Saving -------------------------------------------------------------------------------------

export function openSaveTemplate(project: { path: string; name: string }) {
  useTemplates.setState({ saving: { path: project.path, name: project.name } });
  void loadTemplates();
}

/** `name`, or with the first number that makes it free among the user's templates. */
export function freeName(name: string, list: TemplateInfo[] | null): string {
  const taken = new Set((list ?? []).filter((t) => !t.builtIn).map((t) => t.name.toLowerCase()));
  for (let n = 1; ; n++) {
    const free = n === 1 ? name : `${name} ${n}`;
    if (!taken.has(free.toLowerCase())) return free;
  }
}

/** Saves the project as a template; answers why it could not, or null once it is saved. */
export async function saveTemplate(name: string, empty: EmptyClip[], replace: boolean): Promise<string | null> {
  const { saving } = useTemplates.getState();
  if (!saving) return null;
  try {
    const saved = await api.saveTemplate(saving.path, name.trim(), empty, replace);
    useTemplates.setState({ saving: null });
    await loadTemplates();
    const show = () => {
      showTemplates();
      focusCard(saved.id);
    };
    const team = teamOf(useTeams.getState().view, useTeams.getState().shown)?.team;
    if (team)
      toast({ kind: "success", text: `Saved “${saved.name}” among your own templates.`, action: { label: `Share with ${team.name}…`, run: () => useTeamHome.setState({ sharing: { team: team.id, ids: [saved.id], all: 1 } }) } });
    else toast({ kind: "success", text: `Saved “${saved.name}” as a template`, action: { label: "Show", run: show } });
    return null;
  } catch (e) {
    return plainError(errorText(e));
  }
}

// --- Filling ------------------------------------------------------------------------------------

/** Puts media of the project in its empty shots from the one of the clip `from` on, as one undo step, and says what did not fit. */
export async function fillShots(assetIds: string[], from: string | null) {
  const { edit, snap: before } = useEditor.getState();
  if (!before) return;
  const media = assetIds.map((id) => before.project.assets.find((a) => a.id === id)).filter((a) => !!a);
  const shot = emptyShots(before.project).find((s) => s.clip.id === from);
  const { edits, short, extra } = planFill(before.project, media, from);
  // One file dropped on one shot goes there or nowhere, with the engine's own words for why.
  const single = media.length === 1 && shot ? [{ type: "replaceClip" as const, clipId: shot.clip.id, assetId: media[0].id }] : null;
  const snap = await edit(single ?? edits);
  if (snap && snap.sessionEpoch !== before.sessionEpoch) return;
  // On to the next one, so what is dropped on the preview next fills it too.
  const next = snap && emptyShots(snap.project)[0];
  if (snap && next) {
    const after = emptyShots(snap.project).find((s) => shot && s.clip.startUs >= shot.clip.startUs) ?? next;
    useEditor.getState().seek(after.clip.startUs);
  }
  const names = (list: typeof media) => (list.length === 1 ? list[0].name : `${list.length} files`);
  if (!single && short.length > 0)
    toast({ kind: "warning", text: `${names(short)} ${short.length === 1 ? "is" : "are"} too short for the empty shots. ${short.length === 1 ? "It stays" : "They stay"} in Media.` });
  if (!single && extra.length > 0) toast({ kind: "info", text: `Every shot is filled. ${names(extra)} ${extra.length === 1 ? "stays" : "stay"} in Media.` });
  else if (snap && emptyShots(snap.project).length === 0) toast({ kind: "success", text: "Every shot is filled", action: undoAction(snap) });
}

/** Opens the AI panel with the request to fill the shots in its field, to send or change. */
export const fillWithAi = () => openAi(FILL_WITH_AI);
