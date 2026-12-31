import { useEffect, type ReactNode } from "react";
import { AlertCircle, AudioLines, LayoutTemplate, Loader2, ScrollText, SwatchBook, Trash2, Type } from "lucide-react";
import { api } from "../../lib/api";
import { plural } from "../../lib/beatText";
import { KIND, durationOf, goneIn, restoreItem, teamBlocked, teamSize, useAnswer, useTeamHome } from "../../lib/teamHome";
import { asAccount, useTeams } from "../../lib/teams";
import { formatLength } from "../../lib/time";
import type { TeamEntry, TeamView } from "../../lib/types";
import { Button, IconButton } from "../ui";
import { ItemPicture, Items } from "./items";
import { Empty, PersonMark } from "./parts";
import { valueName } from "./values";

const HEAD = "text-left text-[12px] font-normal text-muted";
const CELL = "border-b border-white/[.06] py-2 align-middle";

function Mark({ entry }: { entry: TeamEntry }) {
  const { kind } = entry.item;
  const box = "relative flex size-10 shrink-0 items-center justify-center overflow-hidden rounded-md text-fg";
  if (kind === "image" || (kind === "lut" && entry.file === "here"))
    return (
      <span className={`${box} bg-raised`}>
        <ItemPicture entry={entry} />
      </span>
    );
  const Icon = kind === "sound" || kind === "youtube-song" ? AudioLines : kind === "template" ? LayoutTemplate : kind === "font" ? Type : kind === "rule" || kind === "setting" ? ScrollText : SwatchBook;
  return (
    <span className={`${box} ${kind === "sound" || kind === "youtube-song" ? "bg-clip-audio" : "bg-white/[.07]"}`}>
      <Icon size={17} />
    </span>
  );
}

function What({ entry }: { entry: TeamEntry }) {
  const { item } = entry;
  const says = typeof item.meta.text === "string" ? item.meta.text : "";
  const detail = [item.kind === "sound" ? (item.meta.role === "effect" ? "Sound" : "Music") : KIND[item.kind], item.kind === "template" && typeof item.meta.shots === "number" && plural(item.meta.shots, "shot"), durationOf(entry) > 0 && item.kind !== "template" && formatLength(durationOf(entry)), says]
    .filter(Boolean)
    .join(", ");
  return (
    <span className="flex min-w-0 items-center gap-4">
      <Mark entry={entry} />
      <span className="flex min-w-0 flex-col gap-0.5">
        <span className="truncate text-[13px] font-semibold text-fg">{item.kind === "setting" ? valueName(item.name) : item.name || says}</span>
        <span className="truncate text-[12px] text-muted">{detail}</span>
      </span>
    </span>
  );
}

function Table({ head, children }: { head: ReactNode; children: ReactNode }) {
  return (
    <table className="w-full table-fixed border-separate border-spacing-0 text-[13px] text-fg">
      <thead>
        <tr>{head}</tr>
      </thead>
      <tbody>{children}</tbody>
    </table>
  );
}

/** What the team deleted, for 30 days: anyone puts it back, an admin deletes it for good. */
export function TeamTrash({ view }: { view: TeamView }) {
  const { team, sync } = view;
  const items = useTeams((s) => s.items[team.id]);
  const { value, error, again } = useAnswer(`trash:${team.id}`, () => asAccount((account) => api.teamItems(account, team.id, null, true)));
  // Whatever changes the library may have changed its trash.
  useEffect(() => again(), [items]);
  const admin = team.role === "admin";
  const blocked = teamBlocked(sync);
  const offline = sync.state === "offline" ? "You're offline. Deleting for good needs the internet." : null;
  if (!value)
    return error ? (
      <Empty icon={<AlertCircle size={28} className="text-danger" />} title="The Trash couldn't be read">
        <span>{error}</span>
        <Button pill onClick={again} className="mt-4">
          Try again
        </Button>
      </Empty>
    ) : (
      <div aria-busy className="flex justify-center pt-16">
        <Loader2 size={20} className="animate-spin text-muted" />
      </div>
    );
  if (value.length === 0) return <Empty title="The Trash is empty">What someone in the team deletes waits here for 30 days.</Empty>;
  return (
    <section aria-label="Trash">
      <div className="mb-3 flex min-h-7 items-center gap-4">
        <p className="min-w-0 flex-1 text-[13px] text-muted">{`Things go for good 30 days after someone deletes them. Until then they count towards the ${teamSize(team.limitBytes)}.`}</p>
        {admin && (
          <Button pill variant="danger" disabled={!!offline || !!blocked} disabledReason={blocked ?? offline ?? undefined} onClick={() => useTeamHome.setState({ asking: { what: "empty", team: team.id } })} className="h-7 shrink-0 px-3 text-[12px]">
            Empty Trash…
          </Button>
        )}
      </div>
      <Table
        head={
          <>
            <th className={`${HEAD} border-b border-white/[.06] pb-2 pl-14`}>Name</th>
            <th className={`${HEAD} w-[18%] border-b border-white/[.06] pb-2`}>Deleted by</th>
            <th className={`${HEAD} w-[86px] border-b border-white/[.06] pb-2`}>Gone in</th>
            <th className={`${HEAD} w-[76px] border-b border-white/[.06] pb-2 text-right!`}>Size</th>
            <th className={`${HEAD} border-b border-white/[.06] pb-2 ${admin ? "w-[136px]" : "w-[100px]"}`} aria-label="Actions" />
          </>
        }
      >
        {value.map((entry) => {
          const days = goneIn(entry.item.deletedAt ?? entry.item.updatedAt);
          return (
            <tr key={entry.item.id} data-trashed={entry.item.name}>
              <td className={CELL}>
                <What entry={entry} />
              </td>
              <td className={CELL}>
                {entry.item.author && (
                  <span className="flex min-w-0 items-center gap-2">
                    <PersonMark name={entry.item.author} />
                    <span className="truncate">{entry.item.author}</span>
                  </span>
                )}
              </td>
              <td className={`${CELL} tabular ${days <= 3 ? "text-warn-fg" : "text-muted"}`}>{days === 0 ? "Today" : plural(days, "day")}</td>
              <td className={`${CELL} tabular text-right text-muted`}>{entry.item.size ? teamSize(entry.item.size) : ""}</td>
              <td className={CELL}>
                <span className="flex items-center justify-end gap-1.5">
                  <Button pill disabled={!!blocked} disabledReason={blocked ?? undefined} onClick={() => void restoreItem(team.id, entry.item.id).then(again)} aria-label={`Restore ${entry.item.name}`} className="h-7 px-3 text-[12px]">
                    Restore
                  </Button>
                  {admin && (
                    <IconButton label={offline ?? `Delete ${entry.item.name || "it"} for good…`} quiet round disabled={!!offline || !!blocked} onClick={() => useTeamHome.setState({ asking: { what: "purge", team: team.id, item: entry } })}>
                      <Trash2 size={14} />
                    </IconButton>
                  )}
                </span>
              </td>
            </tr>
          );
        })}
      </Table>
    </section>
  );
}

/** What takes up the storage, the largest first, to throw away what nobody needs. */
export function Largest({ view, entries }: { view: TeamView; entries: TeamEntry[] }) {
  const sized = entries.filter(({ item }) => item.size).sort((a, b) => (b.item.size ?? 0) - (a.item.size ?? 0));
  if (sized.length === 0) return <Empty title="Nothing takes up space yet">Rules, caption styles and songs from YouTube take none.</Empty>;
  const top = sized[0].item.size ?? 1;
  return (
    <section aria-label="The largest">
      <p className="mb-3 text-[13px] text-muted">The largest first. What you delete stops counting once the Trash is emptied.</p>
      <Items view={view} entries={sized} label="The largest" className="flex max-w-[860px] flex-col">
        {(entry, { more, marked, template: _, ...props }) => (
          <div key={entry.item.id} role="button" aria-label={`${entry.item.name}, ${teamSize(entry.item.size ?? 0)}`} {...props} className={`flex min-h-14 cursor-default items-center gap-4 border-b border-white/[.06] px-1.5 outline-none hover:bg-white/[.03] focus-visible:outline-2 focus-visible:outline-accent ${marked ? "bg-white/[.06]" : ""}`}>
            <div className="min-w-0 flex-1">
              <What entry={entry} />
            </div>
            <span aria-hidden className="h-1 w-28 shrink-0 overflow-hidden rounded-full bg-white/10">
              <span className="block h-full rounded-full bg-accent" style={{ width: `${Math.max(2, ((entry.item.size ?? 0) / top) * 100)}%` }} />
            </span>
            <span className="tabular w-16 shrink-0 text-right text-[12px] text-muted">{teamSize(entry.item.size ?? 0)}</span>
            {more}
          </div>
        )}
      </Items>
    </section>
  );
}
