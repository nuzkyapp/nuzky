import { useState, type ReactNode } from "react";
import { ChevronDown, UserRound } from "lucide-react";
import { useWindowSize } from "../lib/dock";
import { TOP_CAPSULE } from "../lib/layout";
import { useEditor } from "../lib/store";
import { hasTeams, projectTeam, showTeam, useTeams } from "../lib/teams";
import { switchVideo, useMoveBlocked } from "../lib/teamVideo";
import { TeamMark } from "./team/TeamMark";
import { Menu, type MenuEntry } from "./ui";

const MARK = "size-[18px] rounded-[5px] text-[11px]";

export function PersonalMark({ className = MARK }: { className?: string }) {
  return (
    <span aria-hidden className={`flex shrink-0 items-center justify-center bg-white/[.12] text-fg ${className}`}>
      <UserRound size={11} strokeWidth={2.4} />
    </span>
  );
}

/**
 * Personal or one of the account's teams, with their marks: a capsule beside the video's name, or a row at the top of
 * the home sidebar. Nobody without a team sees it. `why` says why it cannot switch now.
 */
function Switcher({ value, onChange, heading, says, why = null, more = [], look }: { value: string | null; onChange: (team: string | null) => void; heading: string; /** What the control is, before what is chosen. */ says: string; why?: string | null; more?: MenuEntry[]; look: "bar" | "mark" | "row" }) {
  const teams = useTeams((s) => s.view?.teams);
  const [menu, setMenu] = useState<{ at: { x: number; y: number }; width: number; keyboard: boolean; back: HTMLElement } | null>(null);
  if (!teams?.length) return null;
  const chosen = teams.find(({ team }) => team.id === value)?.team;
  const name = chosen?.name ?? "Personal";
  const now = chosen?.id ?? null;
  const choice = (id: string | null, label: string, icon: ReactNode): MenuEntry => ({ label, icon, checked: now === id, run: () => now !== id && onChange(id) });
  return (
    <>
      <button
        type="button"
        data-team-switcher
        aria-haspopup="menu"
        aria-expanded={!!menu}
        aria-label={`${says}: ${name}`}
        title={why ?? (look === "mark" ? `${says} ${name}` : says)}
        aria-disabled={!!why || undefined}
        onClick={(e) => {
          if (why) return;
          const r = e.currentTarget.getBoundingClientRect();
          setMenu({ at: { x: r.left, y: r.bottom + 6 }, width: Math.max(226, look === "row" ? r.width : 0), keyboard: e.detail === 0, back: e.currentTarget });
        }}
        className={`group flex min-w-0 shrink-0 items-center text-[13px] font-medium text-fg transition-colors duration-[120ms] ease-out aria-disabled:cursor-not-allowed ${
          look === "row"
            ? "h-9 w-full gap-2 rounded-lg bg-white/[.05] px-2.5 hover:bg-white/[.09] aria-disabled:hover:bg-white/[.05]"
            : `bar rounded-full hover:bg-white/[.13] aria-disabled:hover:bg-white/[.043] ${TOP_CAPSULE} ${look === "mark" ? "gap-1 px-2" : "gap-2 px-2.5"}`
        }`}
      >
        {chosen ? <TeamMark name={chosen.name} /> : <PersonalMark />}
        {look !== "mark" && <span className={`min-w-0 truncate text-left ${look === "row" ? "flex-1" : "max-w-[150px]"} group-aria-disabled:text-muted`}>{name}</span>}
        <ChevronDown size={13} className="shrink-0 text-muted group-aria-disabled:opacity-40" />
      </button>
      {menu && (
        <Menu
          label={heading}
          heading={heading}
          checkAtEnd
          at={menu.at}
          minWidth={menu.width}
          keyboard={menu.keyboard}
          items={[
            choice(null, "Personal", <PersonalMark />),
            ...teams.map(({ team }) => choice(team.id, team.name, <TeamMark name={team.name} />)),
            ...(more.length ? ["separator" as const, ...more] : []),
          ]}
          onClose={(chose) => {
            const { back, keyboard } = menu;
            setMenu(null);
            if (!chose || keyboard) back.focus({ preventScroll: true });
          }}
        />
      )}
    </>
  );
}

/** Whose projects and things the home screen shows, and where new projects go; `more` are actions under the choices. */
export function HomeTeamSwitcher({ more }: { more?: MenuEntry[] }) {
  const shown = useTeams((s) => s.shown);
  return <Switcher look="row" heading="Show" says="Showing" value={shown} onChange={showTeam} more={more} />;
}

/** Whether the open video is a personal one or for a team, beside its name; only the mark in a narrow window. */
export function VideoTeamSwitcher() {
  const shown = useTeams(hasTeams);
  const team = useTeams(projectTeam(useEditor((s) => s.snap?.project)));
  const why = useMoveBlocked();
  const narrow = useWindowSize().w < 1280;
  if (!shown) return null;
  return <Switcher look={narrow ? "mark" : "bar"} heading="This video is for" says="This video is for" value={team?.team.id ?? null} onChange={(id) => void switchVideo(id)} why={why} />;
}
