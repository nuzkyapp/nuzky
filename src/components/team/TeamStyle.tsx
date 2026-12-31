import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { ArrowDown, ArrowUp, ChevronLeft, Ellipsis, FileText, History, Pencil, Plus, Sparkles, Trash2 } from "lucide-react";
import { api } from "../../lib/api";
import { toast, useEditor } from "../../lib/store";
import { useStyle } from "../../lib/style";
import { restyle, ruleWords, teamBlocked, useAnswer, useTeamHome } from "../../lib/teamHome";
import { ended, projectTeam, useTeams } from "../../lib/teams";
import { addToTeam } from "../../lib/teamShare";
import type { TeamEntry, TeamRule, TeamStyle, TeamStyleChange, TeamStyleWaiting, TeamValue, TeamView } from "../../lib/types";
import { Button, Menu, NumberInput, gridKeys, lockedProps, type MenuEntry } from "../ui";
import { CaptionTile, Items, openItem } from "./items";
import { Fold, PersonMark, SectionTitle, TextAction, dayOf } from "./parts";
import { CAPTION_STYLE, VALUES, valueName, valueText } from "../../lib/teamValues";

/** "Captions: two lines at most" is a rule about captions; without a short start before a colon it is about nothing in particular. */
export function ruleOf(typed: string): { heading: string; text: string } {
  const [, heading, text] = /^([^:.,]{1,40}):\s+(\S[\s\S]*)$/.exec(typed.trim()) ?? [];
  return heading && heading.split(/\s+/).length <= 4 ? { heading: heading.trim(), text } : { heading: "", text: typed.trim() };
}

/** The style everyone in the team edits by, and the AI in their videos: what the AI suggests, the rules, the values and the caption styles. */
export function TeamStylePage({ view, entries }: { view: TeamView; entries: TeamEntry[] }) {
  const { team, sync } = view;
  const style = useTeams((s) => s.styles[team.id]);
  const [reading, setReading] = useState(false);
  const blocked = teamBlocked(sync);
  if (!style)
    return (
      <div aria-busy aria-label="Loading the style" className="flex flex-col gap-2">
        {[0, 1, 2].map((i) => (
          <div key={i} className="skeleton h-9 rounded-lg" />
        ))}
      </div>
    );
  if (reading && style.text) return <AsText team={team.name} style={style} onBack={() => setReading(false)} />;
  const captions = entries.filter(({ item }) => item.kind === "caption-style");
  return (
    <div className="flex flex-col gap-7">
      {style.proposals.length > 0 && (
        <section aria-label="Waiting for you" className="flex flex-col gap-2">
          {style.proposals.map((waiting, i) => (
            <Proposal key={waiting.proposal.id} view={view} waiting={waiting} first={i === 0} />
          ))}
        </section>
      )}
      <Rules view={view} style={style} blocked={blocked} onRead={() => setReading(true)} />
      <Values view={view} style={style} captions={captions} blocked={blocked} />
      <section aria-label="Caption styles">
        <SectionTitle title="Caption styles" count={captions.length}>
          {!blocked && <AddCaptionStyle team={team.id} has={captions} />}
        </SectionTitle>
        {captions.length > 0 ? (
          <Items view={view} entries={captions} label="Caption styles" className="grid grid-cols-[repeat(auto-fill,minmax(200px,1fr))] gap-4">
            {(entry, props) => <CaptionTile key={entry.item.id} view={view} entry={entry} props={props} />}
          </Items>
        ) : (
          <p className="text-[13px] text-muted">None yet. Save a caption style in the editor, then share it here.</p>
        )}
      </section>
      <OwnStyle view={view} blocked={blocked} />
    </div>
  );
}

// --- Suggestions --------------------------------------------------------------------------------

const about = (change: TeamStyleChange) => {
  const name = (change.after ?? change.before)?.name ?? "";
  return change.kind === "setting" ? valueName(name) : ruleWords(name, (change.after ?? change.before)?.text ?? "").about || "Rule";
};
const words = (change: TeamStyleChange, said: TeamStyleChange["before"]) => said && (change.kind === "setting" ? valueText(said.name, said.text) : ruleWords(said.name, said.text).text);

/** What an agent wants to change for everyone; nothing changes until a person agrees. */
function Proposal({ view: { team, sync }, waiting: { proposal, outdated }, first }: { view: TeamView; waiting: TeamStyleWaiting; /** Its button is the prominent one. */ first: boolean }) {
  const [busy, setBusy] = useState(false);
  const blocked = teamBlocked(sync);
  const act = async (type: "confirm" | "refuse") => {
    setBusy(true);
    const done = await restyle(team.id, { type, proposal: proposal.id });
    setBusy(false);
    // The keyboard goes on to the next suggestion, or to the rules.
    if (done) requestAnimationFrame(() => document.querySelector<HTMLElement>("[data-proposal] button, [data-new-rule]")?.focus());
    if (done && type === "confirm") toast({ kind: "success", text: `${team.name} edits by it from now on.` });
  };
  return (
    <div role="group" aria-label={`Suggested change: ${proposal.changes.map(about).join(", ")}`} data-proposal={proposal.id} className="flex items-start gap-3.5 rounded-xl bg-white/[.055] p-4 shadow-[inset_0_0_0_1px_rgb(255_255_255/.06)]">
      <span className="flex size-6 shrink-0 items-center justify-center rounded-md bg-accent/[.16] text-accent">
        <Sparkles size={14} />
      </span>
      <div className="flex min-w-0 flex-1 flex-col gap-2.5">
        {proposal.changes.map((change, i) => (
          <div key={i} className="flex flex-col gap-0.5">
            <h3 className="flex items-baseline gap-2 text-[13px] font-semibold text-fg">
              {about(change)}
              <span className="text-[12px] font-normal text-muted">{`${!change.before ? "New" : change.after ? "Change" : "Remove"}${i === 0 ? ", suggested by the AI" : ""}`}</span>
            </h3>
            {change.before && <p className={`text-[13px] line-through [overflow-wrap:anywhere] ${change.after ? "text-muted" : "text-fg/85"}`}>{words(change, change.before)}</p>}
            {change.after && <p className="text-[13px] text-fg [overflow-wrap:anywhere]">{words(change, change.after)}</p>}
          </div>
        ))}
        <p className={`text-[12px] ${outdated ? "text-warn-fg" : "text-muted"}`}>
          {outdated ? "The style changed since, so this no longer fits. Ask the AI again if you still want it." : `${proposal.project ? `From “${proposal.project}”. ` : ""}Once accepted, it holds for everyone in ${ended(team.name)}`}
        </p>
      </div>
      <Button pill disabled={busy || !!blocked} disabledReason={blocked ?? "Just a moment"} onClick={() => void act("refuse")} className="shrink-0">
        {outdated ? "Dismiss" : "Reject"}
      </Button>
      {!outdated && (
        <Button pill variant={first ? "primary" : "secondary"} disabled={busy || !!blocked} disabledReason={blocked ?? "Just a moment"} onClick={() => void act("confirm")} className="shrink-0">
          Accept for the team
        </Button>
      )}
    </div>
  );
}

// --- Rules --------------------------------------------------------------------------------------

function TalkAction({ team }: { team: string }) {
  const fits = useTeams(projectTeam(useEditor((s) => s.snap?.project)))?.team.id === team;
  // The panel's agent goes by the style of the open video.
  const why = fits ? null : "Open a video of the team first. The AI works on the style of the video that is open.";
  return (
    <button type="button" title={why ?? undefined} onClick={() => {
        openItem(null);
        useStyle.setState({ chatOpen: true });
      }} {...lockedProps(why)} className="-mx-1.5 flex h-7 shrink-0 items-center gap-1.5 rounded-md px-1.5 text-[12px] font-medium text-accent hover:underline aria-disabled:cursor-not-allowed aria-disabled:opacity-40 aria-disabled:hover:no-underline">
      <Sparkles size={13} /> Talk it through with AI
    </button>
  );
}

function Rules({ view: { team }, style, blocked, onRead }: { view: TeamView; style: TeamStyle; blocked: string | null; onRead: () => void }) {
  const [draft, setDraft] = useState("");
  const [editing, setEditing] = useState<string | null>(null);
  const [focused, setFocused] = useState<string | null>(null);
  const [menu, setMenu] = useState<{ rule: TeamRule; at: { x: number; y: number; align?: "end" }; keyboard: boolean; back: HTMLElement } | null>(null);
  const open = useTeams((s) => s.item);
  const { rules } = style;
  const stop = rules.some((rule) => rule.id === focused) ? focused : rules[0]?.id;
  const focus = (id: string | undefined) => requestAnimationFrame(() => document.querySelector<HTMLElement>(id ? `[data-item="${id}"]` : "[data-new-rule]")?.focus());

  const add = async () => {
    const rule = ruleOf(draft);
    if (rule.text && (await restyle(team.id, { type: "addRule", ...rule }))) setDraft("");
  };
  const remove = async (rule: TeamRule) => {
    const at = rules.indexOf(rule);
    if (!(await restyle(team.id, { type: "delete", id: rule.id }))) return;
    focus((rules[at + 1] ?? rules[at - 1])?.id);
    const { about, text } = ruleWords(rule.heading, rule.text);
    toast({ kind: "info", text: `Removed “${about || text}” for everyone in ${ended(team.name)}`, action: { label: "Undo", run: () => void restyle(team.id, { type: "restore", id: rule.id }) } });
  };
  const move = async (rule: TeamRule, by: 1 | -1) => {
    const others = rules.filter((r) => r !== rule);
    const to = rules.indexOf(rule) + by;
    if (to < 0 || to >= rules.length) return;
    if (await restyle(team.id, { type: "moveRule", id: rule.id, after: others[to - 1]?.id ?? null })) focus(rule.id);
  };
  const items = (rule: TeamRule): MenuEntry[] => [
    { label: "Change", icon: <Pencil size={15} />, keys: "F2", disabled: blocked, run: () => setEditing(rule.id) },
    { label: "Earlier versions", icon: <History size={15} />, keys: "Enter", run: () => openItem(rule.id) },
    { label: "Move up", icon: <ArrowUp size={15} />, keys: "Alt+↑", disabled: blocked ?? (rule === rules[0] ? "It is the first one." : null), run: () => void move(rule, -1) },
    { label: "Move down", icon: <ArrowDown size={15} />, keys: "Alt+↓", disabled: blocked ?? (rule === rules[rules.length - 1] ? "It is the last one." : null), run: () => void move(rule, 1) },
    "separator",
    { label: "Remove for everyone", icon: <Trash2 size={15} />, keys: "Delete", danger: true, disabled: blocked, run: () => void remove(rule) },
  ];
  const onKeyDown = (rule: TeamRule) => (e: KeyboardEvent<HTMLElement>) => {
    if (e.target !== e.currentTarget) return;
    const run = { F2: () => setEditing(rule.id), Delete: () => void remove(rule), Backspace: () => void remove(rule) }[e.key];
    if (run && !blocked) run();
    else if (e.key === "Enter" || e.key === " ") openItem(open === rule.id ? null : rule.id);
    else if (e.altKey && (e.key === "ArrowUp" || e.key === "ArrowDown")) blocked || void move(rule, e.key === "ArrowUp" ? -1 : 1);
    else if (e.key === "ContextMenu" || (e.shiftKey && e.key === "F10")) {
      const r = e.currentTarget.getBoundingClientRect();
      setMenu({ rule, at: { x: r.left + 12, y: r.bottom }, keyboard: true, back: e.currentTarget });
    } else return;
    e.preventDefault();
    e.stopPropagation();
  };
  const says = `Tell the AI what to do or not to do in every ${team.name} video`;
  return (
    <section aria-label="Rules">
      <SectionTitle title="Rules" count={rules.length}>
        {style.text && (
          <TextAction onClick={onRead}>
            <FileText size={13} /> Read as text
          </TextAction>
        )}
        <span className="w-2" />
        <TalkAction team={team.id} />
      </SectionTitle>
      <div className="flex h-9 items-center gap-2 rounded-lg bg-white/[.06] px-3 shadow-[inset_0_0_0_1px_rgb(255_255_255/.08)] focus-within:shadow-[inset_0_0_0_1px_var(--color-accent)]">
        <Plus size={15} className="shrink-0 text-muted" />
        <input
          data-new-rule
          value={draft}
          maxLength={1200}
          disabled={!!blocked}
          title={blocked ?? undefined}
          onChange={(e) => setDraft(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter") {
              e.preventDefault();
              void add();
            } else if (e.key === "Escape" && draft) {
              e.stopPropagation();
              setDraft("");
            }
          }}
          placeholder={says}
          aria-label={says}
          className="min-w-0 flex-1 bg-transparent text-[13px] text-fg outline-none placeholder:text-muted"
        />
        {draft.trim() && (
          <kbd aria-hidden className="rounded-[5px] bg-white/[.055] px-[5px] py-0.5 font-sans text-[11px] font-medium text-muted">
            ↵
          </kbd>
        )}
      </div>
      {rules.length === 0 && <p className="mt-3 text-[13px] text-muted">{`No rules yet. Start one with what it is about, such as “Captions: two lines at most”.`}</p>}
      <ul aria-label={`Rules of ${team.name}`} data-items onKeyDown={gridKeys("[data-item]")} className="-mx-3 mt-1.5 flex flex-col">
        {rules.map((rule) =>
          editing === rule.id ? (
            <RuleForm
              key={rule.id}
              rule={rule}
              onDone={async (next) => {
                if (next && !(await restyle(team.id, { type: "changeRule", id: rule.id, was: rule.text, ...next }))) return;
                setEditing(null);
                focus(rule.id);
              }}
            />
          ) : (
            <li
              key={rule.id}
              data-item={rule.id}
              tabIndex={rule.id === stop ? 0 : -1}
              aria-label={[ruleWords(rule.heading, rule.text).about, ruleWords(rule.heading, rule.text).text].filter(Boolean).join(": ")}
              aria-current={open === rule.id || undefined}
              onFocus={() => setFocused(rule.id)}
              onClick={(e) => !(e.target as Element).closest("button") && openItem(open === rule.id ? null : rule.id)}
              onDoubleClick={() => !blocked && setEditing(rule.id)}
              onContextMenu={(e) => {
                e.preventDefault();
                setMenu({ rule, at: { x: e.clientX, y: e.clientY }, keyboard: false, back: e.currentTarget });
              }}
              onKeyDown={onKeyDown(rule)}
              className={`grid min-h-[42px] cursor-default grid-cols-[112px_minmax(0,1fr)_auto_auto] items-start gap-x-3 rounded-lg px-3 py-[11px] text-[13px] leading-5 outline-none focus-visible:outline-2 focus-visible:-outline-offset-1 focus-visible:outline-accent ${open === rule.id ? "bg-accent/[.14]" : "hover:bg-white/[.04]"}`}
            >
              <span className="truncate font-semibold text-fg" title={ruleWords(rule.heading, rule.text).about}>
                {ruleWords(rule.heading, rule.text).about}
              </span>
              <span className="text-fg/90 [overflow-wrap:anywhere]">{ruleWords(rule.heading, rule.text).text}</span>
              <Author author={rule.author} at={rule.updatedAt} />
              <button
                type="button"
                tabIndex={-1}
                aria-hidden
                title="More"
                onClick={(e) => {
                  const r = e.currentTarget.getBoundingClientRect();
                  setMenu({ rule, at: { x: r.right, y: r.bottom + 4, align: "end" }, keyboard: false, back: e.currentTarget.closest("li") ?? e.currentTarget });
                }}
                className="-my-0.5 flex h-6 w-6 items-center justify-center rounded-full text-muted transition-colors duration-[120ms] hover:bg-white/[.08] hover:text-fg"
              >
                <Ellipsis size={16} />
              </button>
            </li>
          ),
        )}
      </ul>
      {menu && (
        <Menu
          label={menu.rule.heading || "Rule"}
          items={items(menu.rule)}
          at={menu.at}
          keyboard={menu.keyboard}
          onClose={(chose) => {
            const { back } = menu;
            setMenu(null);
            if (!chose) back.focus();
          }}
        />
      )}
    </section>
  );
}

function Author({ author, at }: { author: string; at: string }) {
  if (!author) return <span className="text-[12px] text-muted">Not sent yet</span>;
  return (
    <span className="flex max-w-[190px] items-center gap-1.5 text-[12px] text-muted" title={`${author}, ${dayOf(at, true)}`}>
      <PersonMark name={author} />
      <span className="truncate">{`${author}, ${dayOf(at)}`}</span>
    </span>
  );
}

/** What the rule is about and what it says, typed in its place: Enter saves, Esc keeps it as it was. */
function RuleForm({ rule, onDone }: { rule: TeamRule; onDone: (next: { heading: string; text: string } | null) => void }) {
  const [was] = useState(() => ruleWords(rule.heading, rule.text));
  const [heading, setHeading] = useState(was.about);
  const [text, setText] = useState(was.text);
  const box = useRef<HTMLLIElement>(null);
  const area = useRef<HTMLTextAreaElement>(null);
  useEffect(() => {
    const el = area.current;
    if (!el) return;
    el.focus();
    el.setSelectionRange(el.value.length, el.value.length);
  }, []);
  useEffect(() => {
    const el = area.current;
    if (!el) return;
    el.style.height = "auto";
    el.style.height = `${el.scrollHeight}px`;
  }, [text]);
  const save = () => {
    const next = { heading: heading.trim(), text: text.trim() };
    if (next.text) onDone(next.heading === was.about && next.text === was.text ? null : next);
  };
  const field = "min-w-0 rounded-md bg-white/[.06] px-2 py-1 text-[13px] text-fg outline-none shadow-[inset_0_0_0_1px_rgb(255_255_255/.08)] focus:shadow-[inset_0_0_0_1px_var(--color-accent)]";
  return (
    <li
      ref={box}
      onKeyDown={(e) => {
        e.stopPropagation();
        if (e.key === "Enter" && !e.shiftKey && !(e.target as Element).closest("button")) {
          e.preventDefault();
          save();
        } else if (e.key === "Escape") {
          e.preventDefault();
          onDone(null);
        }
      }}
      className="grid grid-cols-[112px_minmax(0,1fr)_auto] items-start gap-x-3 rounded-lg bg-white/[.03] px-3 py-1.5"
    >
      <input aria-label="What the rule is about" placeholder="About" value={heading} maxLength={120} onChange={(e) => setHeading(e.target.value)} className={`${field} -ml-2 h-7 font-semibold placeholder:font-normal placeholder:text-muted`} />
      <textarea ref={area} rows={1} aria-label="What the rule says" value={text} maxLength={8000} onChange={(e) => setText(e.target.value)} className={`${field} resize-none overflow-hidden leading-5`} />
      <span className="flex gap-1.5">
        <Button onClick={() => onDone(null)} className="h-7 text-[12px]">
          Cancel
        </Button>
        <Button variant="primary" disabled={!text.trim()} disabledReason="Write the rule first" onClick={save} className="h-7 text-[12px]">
          Save
        </Button>
      </span>
    </li>
  );
}

/** The rules and values as one text, in the words they have on this page. People change them one at a time, so two never overwrite each other. */
function AsText({ team, style, onBack }: { team: string; style: TeamStyle; onBack: () => void }) {
  const said = style.rules.map((rule) => ruleWords(rule.heading, rule.text));
  const abouts = [...new Set(said.map(({ about }) => about))];
  const parts = abouts.map((about) => [about, ...said.filter((rule) => rule.about === about).map((rule) => rule.text)].filter(Boolean).join("\n"));
  const values = style.values.map((value) => `${valueName(value.name)}: ${valueText(value.name, value.value)}`);
  const text = [...parts, ...(values.length > 0 ? [["Set for every video", ...values].join("\n")] : [])].join("\n\n");
  const back = useRef<HTMLButtonElement>(null);
  useEffect(() => back.current?.focus(), []);
  return (
    <section
      aria-label="The style as text"
      onKeyDown={(e) => {
        if (e.key !== "Escape") return;
        e.stopPropagation();
        onBack();
      }}
      className="flex flex-col gap-3"
    >
      <div className="flex items-center gap-3">
        <button ref={back} type="button" onClick={onBack} className="-ml-1.5 flex h-7 items-center gap-1 rounded-md px-1.5 text-[13px] font-medium text-accent hover:underline">
          <ChevronLeft size={14} /> Rules
        </button>
        <p className="text-[12px] text-muted">{`What the AI follows in every video of ${ended(team)} Change it rule by rule.`}</p>
      </div>
      <pre tabIndex={0} className="rounded-xl bg-black/25 p-4 font-sans text-[13px] leading-[1.6] whitespace-pre-wrap text-fg shadow-[inset_0_0_0_1px_rgb(255_255_255/.08)] outline-none select-text [overflow-wrap:anywhere] focus-visible:shadow-[inset_0_0_0_1px_var(--color-accent)]">{text}</pre>
    </section>
  );
}

// --- Values -------------------------------------------------------------------------------------

/** What Nuzky's tools apply by themselves in the team's videos, without the AI reading it. */
function Values({ view: { team }, style, captions, blocked }: { view: TeamView; style: TeamStyle; captions: TeamEntry[]; blocked: string | null }) {
  const [menu, setMenu] = useState<{ at: { x: number; y: number; align: "end" }; keyboard: boolean; back: HTMLElement } | null>(null);
  const [look, setLook] = useState<{ at: { x: number; y: number }; keyboard: boolean; back: HTMLElement } | null>(null);
  const [added, setAdded] = useState<string | null>(null);
  const has = (name: string) => style.values.some((value) => value.name === name);
  const put = (name: string, value: string) => restyle(team.id, { type: "setValue", name, value });
  const first: Record<string, string> = { "edit_transcript shorten_pauses_us": "500000", "edit_transcript keep_before_word_us": "80000", "edit_transcript keep_after_word_us": "120000", "build_captions max_words": "4", "build_captions max_chars": "24", "build_captions y": "0.25" };
  const offered: MenuEntry[] = [
    ...Object.keys(VALUES)
      .filter((name) => !has(name))
      .map((name) => ({ label: valueName(name), run: () => void put(name, first[name]).then((done) => done && setAdded(name)) })),
    ...(has(CAPTION_STYLE) ? [] : [{ label: valueName(CAPTION_STYLE), disabled: captions.length === 0 ? "Share a caption style first." : null, run: () => captions[0] && void put(CAPTION_STYLE, captions[0].item.name) }]),
  ];
  useEffect(() => {
    if (added) document.querySelector<HTMLElement>(`[data-value="${added}"] input`)?.focus();
  }, [added]);
  const remove = async (value: TeamValue) => {
    if (await restyle(team.id, { type: "delete", id: value.id })) toast({ kind: "info", text: `Removed ${valueName(value.name)}.`, action: { label: "Undo", run: () => void restyle(team.id, { type: "restore", id: value.id }) } });
  };
  return (
    <section aria-label="Set for every video">
      <SectionTitle title="Set for every video" count={style.values.length || undefined}>
        {!blocked && offered.length > 0 && (
          <TextAction
            onClick={() => {
              const back = document.activeElement as HTMLElement;
              const r = back.getBoundingClientRect();
              setMenu({ at: { x: r.right, y: r.bottom + 4, align: "end" }, keyboard: true, back });
            }}
          >
            Add…
          </TextAction>
        )}
      </SectionTitle>
      {style.values.length === 0 && <p className="text-[13px] text-muted">Nothing yet. Pauses are cut and captions placed as Nuzky does it for everyone.</p>}
      <ul className="-mx-3 flex flex-col">
        {style.values.map((value) => {
          const form = VALUES[value.name];
          return (
            <li key={value.id} data-value={value.name} className="group/value grid min-h-[38px] grid-cols-[minmax(0,220px)_minmax(0,1fr)_auto_auto] items-center gap-x-3 rounded-lg px-3 py-1 text-[13px] hover:bg-white/[.04]">
              <span className="truncate text-fg" title={valueName(value.name)}>
                {valueName(value.name)}
              </span>
              <span className="flex items-center gap-1.5 text-fg/90">
                {form ? (
                  <>
                    <NumberInput
                      label={valueName(value.name)}
                      value={form.read(value.value)}
                      min={form.min}
                      max={form.max}
                      step={form.step}
                      disabled={!!blocked}
                      onChange={(next) => void put(value.name, form.write(next))}
                      format={(v) => String(Number(v.toFixed(2)))}
                    />
                    <span className="text-[12px] text-muted">{form.unit}</span>
                  </>
                ) : value.name === CAPTION_STYLE && captions.length > 0 && !blocked ? (
                  <button
                    type="button"
                    aria-haspopup="menu"
                    onClick={(e) => {
                      const r = e.currentTarget.getBoundingClientRect();
                      setLook({ at: { x: r.left, y: r.bottom + 4 }, keyboard: e.detail === 0, back: e.currentTarget });
                    }}
                    className="-ml-1.5 rounded-md px-1.5 py-0.5 text-accent hover:underline"
                  >
                    {valueText(value.name, value.value)}
                  </button>
                ) : (
                  <span className="truncate">{valueText(value.name, value.value)}</span>
                )}
              </span>
              <Author author={value.author} at={value.updatedAt} />
              <button type="button" disabled={!!blocked} aria-label={`Remove ${valueName(value.name)}`} title="Remove" onClick={() => void remove(value)} className="flex h-6 w-6 items-center justify-center rounded-full text-muted opacity-0 transition-colors duration-[120ms] group-focus-within/value:opacity-100 group-hover/value:opacity-100 hover:bg-white/[.08] hover:text-fg">
                <Trash2 size={14} />
              </button>
            </li>
          );
        })}
      </ul>
      {menu && (
        <Menu
          label="Add a value"
          items={offered}
          at={menu.at}
          keyboard={menu.keyboard}
          onClose={(chose) => {
            setMenu(null);
            if (!chose) menu.back.focus();
          }}
        />
      )}
      {look && (
        <Menu
          label="Caption style"
          items={captions.map(({ item }) => ({ label: item.name, checked: style.values.some((v) => v.name === CAPTION_STYLE && v.value === item.name), run: () => void put(CAPTION_STYLE, item.name) }))}
          at={look.at}
          keyboard={look.keyboard}
          onClose={() => {
            setLook(null);
            look.back.focus();
          }}
        />
      )}
    </section>
  );
}

// --- The person's own ---------------------------------------------------------------------------

function AddCaptionStyle({ team, has }: { team: string; has: TeamEntry[] }) {
  const [menu, setMenu] = useState<{ at: { x: number; y: number; align: "end" }; back: HTMLElement; keyboard: boolean } | null>(null);
  const own = useAnswer("own", () => api.captionStyles()).value ?? [];
  const names = own.map((style) => style.name).filter((name) => !has.some(({ item }) => item.name.toLowerCase() === name.toLowerCase()));
  if (names.length === 0) return null;
  return (
    <>
      <button
        type="button"
        aria-haspopup="menu"
        onClick={(e) => {
          const r = e.currentTarget.getBoundingClientRect();
          setMenu({ at: { x: r.right, y: r.bottom + 4, align: "end" }, back: e.currentTarget, keyboard: e.detail === 0 });
        }}
        className="-mx-1.5 flex h-7 items-center rounded-md px-1.5 text-[12px] font-medium text-accent hover:underline"
      >
        Share one of yours…
      </button>
      {menu && (
        <Menu
          label="Your caption styles"
          items={names.map((name) => ({ label: name, run: () => void addToTeam({ team, kind: "caption-style", names: [name], rights: false, ids: [`caption-style:${name}`] }) }))}
          at={menu.at}
          keyboard={menu.keyboard}
          onClose={(chose) => {
            setMenu(null);
            if (!chose) menu.back.focus();
          }}
        />
      )}
    </>
  );
}

function OwnStyle({ view: { team }, blocked }: { view: TeamView; blocked: string | null }) {
  const rules = useAnswer("own", () => api.teamOwnStyle()).value?.rules ?? [];
  return (
    <Fold title="From your own style" count={rules.length} note="Used only where the team says nothing">
      <ul className="-mx-3 flex flex-col">
        {rules.map((rule, i) => (
          <li key={i} className="grid grid-cols-[112px_minmax(0,1fr)] items-start gap-x-3 px-3 py-2 text-[13px] leading-5">
            <span className="truncate font-medium text-fg/85">{rule.kind === "setting" ? "" : ruleWords(rule.name, rule.text).about}</span>
            <span className="text-muted [overflow-wrap:anywhere]">{rule.kind === "setting" ? `${valueName(rule.name)}: ${valueText(rule.name, rule.text)}` : ruleWords(rule.name, rule.text).text}</span>
          </li>
        ))}
      </ul>
      <Button pill disabled={!!blocked} disabledReason={blocked ?? undefined} onClick={() => useTeamHome.setState({ bringing: team.id })} className="mt-2">
        Bring some to the team…
      </Button>
    </Fold>
  );
}

