import { useEffect, useMemo, useState, type ReactNode } from "react";
import { AlertCircle, AudioLines, LayoutTemplate, Loader2, Palette, SwatchBook, Type } from "lucide-react";
import { api, errorText, plainError } from "../../lib/api";
import { plural } from "../../lib/beatText";
import { closeSettings } from "../../lib/settings";
import { toast } from "../../lib/store";
import { MAC } from "../../lib/system";
import { loadThumbnails, ruleWords, teamSize, useAnswer, useTeamHome } from "../../lib/teamHome";
import { asAccount, ended, loadTeamItems, openTeamHome, shareOwnStyle, teamOf, useTeams } from "../../lib/teams";
import { formatLength } from "../../lib/time";
import type { OwnStyleRule, TeamItemKind, TeamSuggestion } from "../../lib/types";
import { BrandIcon, brandColor } from "../BrandIcons";
import { Button, Checkbox, FadeImg, ProgressBar } from "../ui";
import { BrowserFailed, openWebPage } from "../WebPage";
import { TeamDialog } from "./parts";
import { valueName, valueText } from "../../lib/teamValues";

type Section = "style" | "caption-style" | "template" | "image" | "sound" | "font" | "lut";

const TITLES: Record<Section, string> = { style: "Style rules", "caption-style": "Caption styles", template: "Templates", image: "Images", sound: "Music and sounds", font: "Fonts", lut: "Filters" };
const ORDER: Section[] = ["style", "caption-style", "template", "image", "sound", "font", "lut"];
const sectionOf = (kind: TeamItemKind): Section => (kind === "youtube-song" ? "sound" : (kind as Section));
const NONE: TeamSuggestion[] = [];
const HERE = MAC ? "your Mac" : "your computer";

const ruleKey = (rule: OwnStyleRule) => `${rule.kind}:${rule.name}:${rule.text}`;

const listed = (names: string[]) => (names.length <= 3 ? names.join(", ") : `${names.slice(0, 2).join(", ")} and ${names.length - 2} more`);

/** A new team with its first content, in one window. */
export function NewTeamDialog() {
  const open = useTeamHome((s) => s.founding);
  return open && <Content team={null} onClose={() => useTeamHome.setState({ founding: false })} />;
}

/** The same choice for a team that is there: what the person has and the team lacks. */
export function BringDialog() {
  const team = useTeamHome((s) => s.bringing);
  return team && <Content key={team} team={team} onClose={() => useTeamHome.setState({ bringing: null })} />;
}

function Content({ team, onClose }: { team: string | null; onClose: () => void }) {
  const there = useTeams((s) => teamOf(s.view, team)?.team);
  const limit = there?.limitBytes ?? 2 ** 30;
  const [name, setName] = useState("");
  const [off, setOff] = useState<Set<string>>(new Set());
  const [shown, setShown] = useState<Section | null>(null);
  const [rights, setRights] = useState(false);
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [noBrowser, setNoBrowser] = useState<string | null>(null);
  const things = useAnswer(`things:${team}`, () => asAccount((account) => api.teamSuggestions(account, team)));
  const own = useAnswer("style", () => api.teamOwnStyle());
  const has = useTeams((s) => (team ? s.styles[team] : undefined));
  const suggestions = things.value ?? NONE;
  const rules = useMemo(
    () => (own.value?.rules ?? []).filter((rule) => !has?.rules.some((r) => r.heading === rule.name && r.text === rule.text) && !has?.values.some((v) => v.name === rule.name && v.value === rule.text)),
    [own.value, has],
  );
  const loading = (!things.value && !things.error) || (!own.value && !own.error);
  useEffect(() => loadThumbnails(suggestions.map((s) => s.thumbnail)), [suggestions]);

  const inSection = (section: Section) => suggestions.filter((s) => sectionOf(s.kind) === section);
  const keysOf = (section: Section) => (section === "style" ? rules.map(ruleKey) : inSection(section).map((s) => s.id));
  const sections = ORDER.filter((section) => keysOf(section).length > 0);
  const current = shown && sections.includes(shown) ? shown : sections[0];
  const needs = (section: Section) => section !== "style" && inSection(section).some((s) => s.needsRights);
  /** What cannot go before the rights are confirmed stays out until then. */
  const goes = (s: TeamSuggestion) => !off.has(s.id) && (rights || !s.needsRights);
  const chosen = suggestions.filter(goes);
  const chosenRules = rules.filter((rule) => !off.has(ruleKey(rule)));
  const bytes = chosen.reduce((sum, s) => sum + s.bytes, 0);
  const used = (there?.usedBytes ?? 0) + bytes;
  const nothing = chosen.length === 0 && chosenRules.length === 0;

  const toggle = (keys: string[], on: boolean) => {
    const next = new Set(off);
    for (const key of keys) if (on) next.delete(key);
    else next.add(key);
    setOff(next);
  };

  const why = busy ?? (!team && !name.trim() ? "Give the team a name" : used > limit ? `That is more than the ${teamSize(limit)} of a team` : loading ? "Looking through what you have" : team && nothing ? "Choose something first" : null);
  const make = async () => {
    if (why) return;
    setError(null);
    setBusy(team ? "Adding…" : "Making the team…");
    let id = team;
    try {
      const made = id ? there : await asAccount((account) => api.teamCreate(account, name.trim()));
      if (!made) return;
      id = made.id;
      const failed: string[] = [];
      try {
        if (chosenRules.length > 0) await shareOwnStyle(made.id, chosenRules);
        const plain = chosen.filter((s) => !s.asks).map((s) => s.id);
        if (plain.length > 0) failed.push(...(await asAccount((account) => api.teamAddOwn(account, made.id, plain, rights))).failed);
      } catch (e) {
        failed.push(plainError(errorText(e)));
      }
      onClose();
      closeSettings();
      openTeamHome(made.id);
      void loadTeamItems(made.id);
      toast(team ? { kind: "success", text: `Added to ${ended(made.name)}` } : { kind: "success", text: `${made.name} is ready.`, action: { label: "Invite people", run: () => openTeamHome(made.id, "people") } });
      for (const text of failed) toast({ kind: "error", text });
      const asking = chosen.filter((s) => s.asks).map((s) => s.id.replace(/^template:/, ""));
      if (asking.length > 0) useTeamHome.setState({ sharing: { team: made.id, ids: asking, all: asking.length, rights } });
    } catch (e) {
      if (!errorText(e).startsWith("CANCELLED")) setError(plainError(errorText(e)));
    } finally {
      setBusy(null);
    }
  };
  const close = () => {
    if (busy) void api.teamCancel();
    onClose();
  };

  return (
    <TeamDialog
      title={team ? `Add what you have to ${there?.name ?? "the team"}` : "New team"}
      onClose={close}
      closable
      width="h-[660px] w-[920px]"
      header={
        !team && (
          <label className="flex items-center gap-4">
            <span className="w-[76px] shrink-0 text-[13px] text-muted">Team name</span>
            <input
              data-autofocus
              value={name}
              maxLength={80}
              placeholder="Your company, club or crew"
              onChange={(e) => {
                setName(e.target.value);
                setError(null);
              }}
              onKeyDown={(e) => e.key === "Enter" && void make()}
              className="h-[34px] min-w-0 flex-1 rounded-lg border border-white/[.08] bg-white/[.055] px-3 text-[13px] text-fg outline-none placeholder:text-muted focus:border-accent"
            />
          </label>
        )
      }
      footer={
        <>
          <div className="flex min-w-0 flex-1 flex-col gap-1">
            {error ? (
              <p role="alert" className="flex items-start gap-1.5 text-[12px] text-fg">
                <AlertCircle size={14} className="mt-px shrink-0 text-danger" /> {error}
              </p>
            ) : noBrowser ? (
              <BrowserFailed url={noBrowser} />
            ) : (
              <>
                <p className="tabular flex items-center gap-3 text-[12px] text-muted">
                  <span aria-hidden className="h-1 w-[120px] shrink-0 overflow-hidden rounded-full bg-white/10">
                    <span className={`block h-full rounded-full ${used > limit ? "bg-danger" : "bg-accent"}`} style={{ width: `${Math.min(100, (used / limit) * 100)}%` }} />
                  </span>
                  {`${teamSize(used)} of ${teamSize(limit)}. Videos are never shared.`}
                </p>
                {!team && (
                  <p className="text-[12px] text-muted">
                    By making a team you agree to the{" "}
                    <button type="button" onClick={() => openWebPage("teamTerms", setNoBrowser)} className="text-accent hover:underline">
                      terms for teams
                    </button>
                    .
                  </p>
                )}
              </>
            )}
          </div>
          <Button pill onClick={close} className="shrink-0">
            Cancel
          </Button>
          <Button pill variant="primary" disabled={!!why} disabledReason={why ?? undefined} onClick={() => void make()} className="shrink-0">
            {busy && <Loader2 size={14} className="animate-spin" />}
            {busy ?? (team ? "Add to the team" : "Make team")}
          </Button>
        </>
      }
    >
      {loading ? (
        <div role="status" className="flex min-h-0 flex-1 flex-col items-center justify-center gap-3 text-[13px] text-muted">
          <ProgressBar value={0} label="Looking through what you have" className="w-40" />
          Looking through what you have…
        </div>
      ) : sections.length === 0 ? (
        <div className="flex min-h-0 flex-1 flex-col items-center justify-center gap-1 px-10 text-center text-[13px] text-muted">
          <span className="text-[15px] font-semibold text-fg">{team ? "The team has everything you have" : "Start with a name"}</span>
          {team ? "New music, templates and styles of yours show here." : "Logos, music, templates and rules go in once the team is made."}
          {things.error && <span className="mt-3">{things.error}</span>}
        </div>
      ) : (
        <div className="flex min-h-0 flex-1">
          <div className="flex w-[383px] shrink-0 flex-col overflow-y-auto border-r border-white/[.08] px-3 py-4 max-[899px]:w-[280px]">
            <h3 className="mb-1.5 px-3 text-[13px] font-semibold text-fg">{team ? "What you already have" : "Put in what you already have"}</h3>
            {sections.map((section) => {
              const keys = keysOf(section);
              const going = section === "style" ? chosenRules.length : inSection(section).filter(goes).length;
              const waits = needs(section) && !rights && going === 0;
              const size = section === "style" ? 0 : inSection(section).filter(goes).reduce((sum, s) => sum + s.bytes, 0);
              return (
                <div key={section} className={`relative flex min-h-[52px] items-center gap-3 rounded-[10px] px-3 py-1.5 ${current === section ? "bg-white/[.1]" : "hover:bg-white/[.04]"}`}>
                  <span className="z-[1] flex">
                    <Checkbox
                      label={TITLES[section]}
                      hideLabel
                      checked={going === keys.length}
                      mixed={going > 0 && going < keys.length}
                      onChange={(on) => {
                        if (on && needs(section) && !rights) setShown(section);
                        toggle(keys, on);
                      }}
                    />
                  </span>
                  <button type="button" aria-pressed={current === section} onClick={() => setShown(section)} className="flex min-w-0 flex-1 items-center gap-3 text-left outline-none after:absolute after:inset-0 after:rounded-[10px] focus-visible:after:outline-2 focus-visible:after:outline-accent">
                    <span className="flex min-w-0 flex-1 flex-col gap-0.5">
                      <span className="text-[13px] font-semibold text-fg">{TITLES[section]}</span>
                      <span className="truncate text-[12px] text-muted">{waits ? "Confirm the rights first" : section === "style" ? `${going} of ${plural(keys.length, "rule")}` : going < keys.length ? `${going} of ${keys.length}` : listed(inSection(section).map((s) => s.name))}</span>
                    </span>
                    {size > 0 && <span className="tabular shrink-0 text-[12px] text-muted">{teamSize(size)}</span>}
                  </button>
                </div>
              );
            })}
          </div>
          <div className="flex min-w-0 flex-1 flex-col overflow-y-auto px-6 py-4">
            {current === "style" ? (
              <StyleRules rules={rules} leftOut={own.value?.leftOut ?? 0} off={off} onToggle={(key, on) => toggle([key], on)} />
            ) : (
              current && <Things title={TITLES[current]} list={inSection(current)} goes={(s) => goes(s)} onToggle={(s, on) => toggle([s.id], on)} rights={rights} onRights={needs(current) ? setRights : null} />
            )}
          </div>
        </div>
      )}
    </TeamDialog>
  );
}

function StyleRules({ rules, leftOut, off, onToggle }: { rules: OwnStyleRule[]; leftOut: number; off: Set<string>; onToggle: (key: string, on: boolean) => void }) {
  return (
    <>
      <h3 className="mb-2 text-[13px] font-semibold text-fg">{`Exactly this leaves ${HERE}`}</h3>
      <ul data-leaves>
        {rules.map((rule) => {
          const key = ruleKey(rule);
          const on = !off.has(key);
          const { about: name, text } = rule.kind === "setting" ? { about: valueName(rule.name), text: valueText(rule.name, rule.text) } : ruleWords(rule.name, rule.text);
          return (
            <li key={key} className="border-t border-white/[.06] py-2">
              <Checkbox label={`${name}: ${text}`} checked={on} onChange={(next) => onToggle(key, next)}>
                <span className={`grid min-w-0 flex-1 gap-x-3 text-[13px] leading-[18px] grid-cols-[88px_minmax(0,1fr)] ${on ? "text-fg" : "text-muted"}`}>
                  <span className="font-semibold [overflow-wrap:anywhere]">{name}</span>
                  <span className="[overflow-wrap:anywhere] whitespace-pre-wrap">{text}</span>
                </span>
              </Checkbox>
            </li>
          );
        })}
      </ul>
      <h3 className="mt-5 mb-1 text-[13px] font-semibold text-fg">{`Stays on ${HERE}`}</h3>
      <p className="text-[12px] leading-[18px] text-muted">
        {`The names of your recordings and the quotes Nuzky learned from${leftOut > 0 ? `, and ${plural(leftOut, "rule")} that ${leftOut === 1 ? "names" : "name"} one` : ""}.`}
      </p>
    </>
  );
}

const ICONS: Partial<Record<TeamItemKind, ReactNode>> = { sound: <AudioLines size={18} />, "youtube-song": <AudioLines size={18} />, template: <LayoutTemplate size={17} />, font: <Type size={17} />, lut: <Palette size={17} />, "caption-style": <SwatchBook size={17} /> };

function Things({ title, list, goes, onToggle, rights, onRights }: { title: string; list: TeamSuggestion[]; goes: (s: TeamSuggestion) => boolean; onToggle: (s: TeamSuggestion, on: boolean) => void; rights: boolean; onRights: ((on: boolean) => void) | null }) {
  const pictures = useTeamHome((s) => s.pictures);
  const songs = list.some((s) => s.kind === "youtube-song");
  const line = (s: TeamSuggestion): ReactNode => {
    if (s.kind === "youtube-song")
      return (
        <span className="flex items-center gap-1.5">
          <BrandIcon brand="youtube" size={14} color={brandColor("youtube")} /> From YouTube, shared as a link
        </span>
      );
    if (s.asks) return "Asks about its videos or music once the team is made";
    return s.credit ?? (s.kind === "image" ? "In several of your videos" : s.kind === "caption-style" ? "" : `On ${HERE}`);
  };
  return (
    <>
      <h3 className="mb-2 text-[13px] font-semibold text-fg">{title}</h3>
      {onRights && (
        <div className="order-last mt-3 rounded-[10px] bg-white/[.045] px-3.5 py-3 shadow-[inset_0_0_0_1px_rgb(255_255_255/.08)]">
          <Checkbox label="I have the rights to share these with my team" checked={rights} onChange={onRights}>
            <span className="flex flex-col gap-1">
              <span className="text-[13px] leading-[18px] font-semibold text-fg">I have the rights to share these with my team</span>
              <span className="text-[12px] text-muted">{songs ? "The music, the sounds and the fonts. YouTube songs go as a link, so everyone downloads them from YouTube." : "The music, the sounds and the fonts, on every computer and phone of the team."}</span>
            </span>
          </Checkbox>
        </div>
      )}
      <ul className="flex flex-col">
        {list.map((s) => {
          const picture = s.thumbnail ? pictures[s.thumbnail] : null;
          const detail = line(s);
          return (
            <li key={s.id} className="py-1.5">
              <div className={`flex items-center gap-2.5 ${goes(s) ? "" : "opacity-60"}`}>
                <Checkbox label={s.name} hideLabel checked={goes(s)} disabled={s.needsRights && !rights} title={s.needsRights && !rights ? "Confirm the rights first" : undefined} onChange={(on) => onToggle(s, on)} />
                <span className={`relative flex size-10 shrink-0 items-center justify-center overflow-hidden rounded-md text-fg ${s.kind === "sound" || s.kind === "youtube-song" ? "bg-clip-audio" : "bg-white/[.07]"}`}>
                  {picture ? <FadeImg src={picture} alt="" draggable={false} className="absolute inset-0 h-full w-full object-contain" /> : ICONS[s.kind]}
                </span>
                <span className="flex min-w-0 flex-1 flex-col gap-0.5">
                  <span className="truncate text-[13px] text-fg" title={s.name}>
                    {s.name}
                  </span>
                  {detail && <span className="truncate text-[12px] text-muted">{detail}</span>}
                </span>
                <span className="tabular shrink-0 text-[12px] text-muted">{s.durationUs ? formatLength(s.durationUs) : s.bytes > 0 ? teamSize(s.bytes) : ""}</span>
              </div>
            </li>
          );
        })}
      </ul>
    </>
  );
}
