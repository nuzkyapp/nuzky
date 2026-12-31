import { useEffect, useRef, useState } from "react";
import { AlertCircle, ChevronDown, Ellipsis, Loader2, Mail, UserMinus } from "lucide-react";
import { api, errorText, plainError } from "../../lib/api";
import { plural } from "../../lib/beatText";
import { showError, toast } from "../../lib/store";
import { daysLeft, needsNet, teamSize, useAnswer, useTeamHome } from "../../lib/teamHome";
import { asAccount, ended, useTeams } from "../../lib/teams";
import type { TeamItemKind, TeamMember, TeamPeople, TeamRole, TeamStorage, TeamView } from "../../lib/types";
import { Button, Menu, type MenuEntry } from "../ui";
import { TeamDialog, PersonMark, SectionTitle } from "./parts";

/** Goes to People with the keyboard in the field for an email. */
export function askInvite() {
  useTeams.setState({ tab: "people", item: null });
  let tries = 0;
  const focus = () => {
    const field = document.querySelector<HTMLElement>("[data-invite]");
    if (field) field.focus();
    else if (tries++ < 60) requestAnimationFrame(focus);
  };
  requestAnimationFrame(focus);
}

const GROUP = "flex flex-col rounded-[10px] border border-white/[.05] bg-white/[.024]";
const ROW = "flex min-h-14 items-center gap-3 border-t border-white/[.05] px-3.5 py-2 first:border-t-0";
const SMALL = "h-7 shrink-0 px-3 text-[12px]";
const ROLE: Record<TeamRole, string> = { admin: "Admin", member: "Member" };
const ONLY_ADMIN = "You're the only admin. Make somebody else one first.";

/** Who is in the team and who may do what, the invitations that wait, how to go, and what takes up its storage. */
export function People({ view }: { view: TeamView }) {
  const { team, sync } = view;
  const people = useAnswer(`${team.id}:${team.members}:${team.role}:${sync.state === "offline"}`, () => asAccount((account) => api.teamPeople(account, team.id)));
  const admin = team.role === "admin";
  const act = async (run: (account: string) => Promise<TeamPeople>) => {
    try {
      people.set(await asAccount(run));
      return true;
    } catch (e) {
      showError(e);
      people.again();
      return false;
    }
  };
  return (
    <div className="@container">
      <div className="grid gap-x-12 gap-y-8 @min-[820px]:grid-cols-[minmax(0,1fr)_320px]">
        <div className="flex min-w-0 flex-col gap-6">
          {admin ? <Invite view={view} onDone={people.set} /> : <p className="text-[13px] text-muted">Only an admin can invite and remove people.</p>}
          {people.value ? (
            <Members view={view} people={people.value} act={act} />
          ) : people.error ? (
            <div role="alert" className="flex items-center gap-3 text-[13px] text-muted">
              <AlertCircle size={16} className="shrink-0" />
              <span className="min-w-0 flex-1">{needsNet(sync, "You're offline. Who is in the team shows once you're online.") ?? people.error}</span>
              <Button pill onClick={people.again} className={SMALL}>
                Try again
              </Button>
            </div>
          ) : (
            <div aria-busy aria-label="Loading the people" className="flex flex-col gap-2">
              {[0, 1].map((i) => (
                <div key={i} className="skeleton h-14 rounded-lg" />
              ))}
            </div>
          )}
          <Going view={view} people={people.value} />
        </div>
        <StorageCard view={view} />
      </div>
    </div>
  );
}

function Invite({ view: { team, sync }, onDone }: { view: TeamView; onDone: (people: TeamPeople) => void }) {
  const [email, setEmail] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const why = sync.state === "blocked" ? "This team can't be used now." : sync.state === "offline" ? "You're offline. Inviting needs the internet." : !email.trim() ? "Type an email address first" : busy ? "Sending" : null;
  const send = async () => {
    if (why) return;
    setBusy(true);
    setError(null);
    try {
      onDone(await asAccount((account) => api.teamInvite(account, team.id, email.trim())));
      toast({ kind: "success", text: `Invited ${email.trim()}. The link in the email works for 7 days.` });
      setEmail("");
    } catch (e) {
      setError(plainError(errorText(e)));
    } finally {
      setBusy(false);
    }
  };
  return (
    <section aria-label="Invite">
      <div className="flex gap-2">
        <label className={`flex h-[34px] min-w-0 flex-1 items-center gap-2.5 rounded-lg bg-white/[.06] px-3 focus-within:shadow-[inset_0_0_0_1px_var(--color-accent)] ${error ? "shadow-[inset_0_0_0_1px_var(--color-danger)]" : "shadow-[inset_0_0_0_1px_rgb(255_255_255/.08)]"}`}>
          <Mail size={15} className="shrink-0 text-muted" />
          <input
            data-invite
            type="email"
            spellCheck={false}
            autoComplete="off"
            value={email}
            maxLength={254}
            placeholder="name@company.com"
            aria-label="Email of the person to invite"
            aria-invalid={!!error || undefined}
            onChange={(e) => {
              setEmail(e.target.value);
              setError(null);
            }}
            onKeyDown={(e) => {
              if (e.key === "Enter") void send();
              else if (e.key === "Escape" && email) {
                e.stopPropagation();
                setEmail("");
              }
            }}
            className="min-w-0 flex-1 bg-transparent text-[13px] text-fg outline-none placeholder:text-muted"
          />
        </label>
        <Button variant="primary" pill disabled={!!why} disabledReason={why ?? undefined} onClick={() => void send()} className="h-[34px] shrink-0">
          {busy && <Loader2 size={14} className="animate-spin" />}
          Send invitation
        </Button>
      </div>
      <p role={error ? "alert" : undefined} className={`mt-1.5 text-[12px] ${error ? "text-danger" : "text-muted"}`}>
        {error ?? "They join as a member. The link works for 7 days."}
      </p>
    </section>
  );
}

type OpenMenu = { items: MenuEntry[]; label: string; at: { x: number; y: number; align?: "end" }; keyboard: boolean; back: HTMLElement };

function Members({ view: { team, sync }, people, act }: { view: TeamView; people: TeamPeople; act: (run: (account: string) => Promise<TeamPeople>) => Promise<boolean> }) {
  const [menu, setMenu] = useState<OpenMenu | null>(null);
  const [removing, setRemoving] = useState<TeamMember | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const admin = team.role === "admin";
  const offline = sync.state === "offline" ? "You're offline. This needs the internet." : null;
  const admins = people.members.filter((m) => m.role === "admin").length;
  const once = async (key: string, run: (account: string) => Promise<TeamPeople>) => {
    setBusy(key);
    const done = await act(run);
    setBusy(null);
    return done;
  };
  const show = (e: React.MouseEvent<HTMLButtonElement>, label: string, items: MenuEntry[]) => {
    const r = e.currentTarget.getBoundingClientRect();
    setMenu({ items, label, at: { x: r.right, y: r.bottom + 4, align: "end" }, keyboard: e.detail === 0, back: e.currentTarget });
  };
  const role = (member: TeamMember, to: TeamRole, does: string): MenuEntry => ({
    label: ROLE[to],
    shortcut: does,
    checked: member.role === to,
    disabled: member.role !== to && member.me && admins === 1 ? ONLY_ADMIN : null,
    run: () => member.role !== to && void once(member.id, (account) => api.teamSetRole(account, team.id, member.id, to)),
  });
  return (
    <>
      <section aria-label="People">
        <SectionTitle title="People" count={people.members.length} />
        <ul className={GROUP}>
          {people.members.map((member) => (
            <li key={member.id} data-member={member.email} className={ROW}>
              <PersonMark name={member.name} className="size-8 text-[13px]" />
              <div className="flex min-w-0 flex-1 flex-col gap-0.5">
                <span className="truncate text-[13px] font-semibold text-fg">
                  {member.name} {member.me && <span className="font-normal text-muted">you</span>}
                </span>
                <span className="truncate text-[12px] text-muted" title={member.email}>
                  {member.email}
                </span>
              </div>
              {admin ? (
                <button
                  type="button"
                  aria-haspopup="menu"
                  aria-label={`${member.name} is ${member.role === "admin" ? "an admin" : "a member"}. Change it`}
                  aria-disabled={!!offline || undefined}
                  title={offline ?? undefined}
                  onClick={(e) =>
                    !offline &&
                    show(e, `Role of ${member.name}`, [role(member, "admin", "Also invites, removes, deletes for good"), role(member, "member", "Uses, adds and changes everything")])
                  }
                  className="flex h-7 w-[92px] shrink-0 items-center justify-between rounded-md border border-white/[.08] bg-white/[.055] pr-2 pl-2.5 text-[12px] font-medium text-fg hover:bg-white/[.09] aria-disabled:cursor-not-allowed aria-disabled:opacity-40"
                >
                  {ROLE[member.role]}
                  {busy === member.id ? <Loader2 size={12} className="animate-spin text-muted" /> : <ChevronDown size={13} className="text-muted" />}
                </button>
              ) : (
                <span className="text-[12px] text-muted">{ROLE[member.role]}</span>
              )}
              {admin &&
                (member.me ? (
                  <span className="w-6" />
                ) : (
                  <button
                    type="button"
                    aria-haspopup="menu"
                    aria-label={`More for ${member.name}`}
                    onClick={(e) => show(e, member.name, [{ label: "Remove from the team…", icon: <UserMinus size={15} />, danger: true, disabled: offline, run: () => setRemoving(member) }])}
                    className="flex h-6 w-6 shrink-0 items-center justify-center rounded-full text-muted hover:bg-white/[.08] hover:text-fg"
                  >
                    <Ellipsis size={16} />
                  </button>
                ))}
            </li>
          ))}
        </ul>
      </section>
      {people.invites.length > 0 && (
        <section aria-label="Invited">
          <SectionTitle title="Invited" count={people.invites.length} />
          <ul className={GROUP}>
            {people.invites.map((invite) => {
              const left = daysLeft(invite.expiresAt);
              return (
                <li key={invite.id} data-invited={invite.email} className={ROW}>
                  <span className="flex size-8 shrink-0 items-center justify-center rounded-full text-muted shadow-[inset_0_0_0_1px_rgb(255_255_255/.14)]">
                    <Mail size={14} />
                  </span>
                  <div className="flex min-w-0 flex-1 flex-col gap-0.5">
                    <span className="truncate text-[13px] font-semibold text-fg">{invite.email}</span>
                    <span className="text-[12px] text-muted">{left > 0 ? `The link works ${plural(left, "more day")}` : "The link no longer works"}</span>
                  </div>
                  <Button
                    pill
                    disabled={!!offline || busy === invite.id}
                    disabledReason={offline ?? "Sending"}
                    onClick={() => void once(invite.id, (account) => api.teamInvite(account, team.id, invite.email)).then((done) => done && toast({ kind: "success", text: `Sent ${invite.email} a new link. It works for 7 days.` }))}
                    className={SMALL}
                  >
                    Send again
                  </Button>
                  <Button pill disabled={!!offline || busy === invite.id} disabledReason={offline ?? undefined} onClick={() => void once(invite.id, (account) => api.teamWithdrawInvite(account, team.id, invite.id))} className={SMALL} aria-label={`Withdraw the invitation of ${invite.email}`}>
                    Withdraw
                  </Button>
                </li>
              );
            })}
          </ul>
        </section>
      )}
      {menu && (
        <Menu
          label={menu.label}
          items={menu.items}
          at={menu.at}
          keyboard={menu.keyboard}
          onClose={(chose) => {
            setMenu(null);
            if (!chose || document.activeElement === document.body) menu.back.focus();
          }}
        />
      )}
      {removing && (
        <TeamDialog
          title={`Remove ${removing.name} from ${team.name}?`}
          onClose={() => setRemoving(null)}
          footer={
            <>
              <Button pill data-autofocus onClick={() => setRemoving(null)}>
                Cancel
              </Button>
              <Button
                pill
                variant="danger"
                onClick={() => {
                  setRemoving(null);
                  void once(removing.id, (account) => api.teamRemoveMember(account, team.id, removing.id)).then((done) => done && toast({ kind: "info", text: `Removed ${removing.name} from ${ended(team.name)}` }));
                }}
              >
                Remove
              </Button>
            </>
          }
        >
          <p className="mt-2 text-[13px] leading-[19px] text-fg/85">The team's things disappear from their Nuzky once it is online. What they added stays with the team, and their videos stay with them.</p>
        </TeamDialog>
      )}
    </>
  );
}

/** The team's name, leaving it and closing it. */
function Going({ view: { team, sync }, people }: { view: TeamView; people: TeamPeople | null }) {
  const admin = team.role === "admin";
  const offline = sync.state === "offline" ? "You're offline. This needs the internet." : null;
  const ask = (what: "leave" | "close" | "rename") => useTeamHome.setState({ asking: { what, team: team.id } });
  const row = (title: string, detail: string, button: React.ReactNode) => (
    <div className={ROW}>
      <div className="flex min-w-0 flex-1 flex-col gap-0.5">
        <span className="truncate text-[13px] font-semibold text-fg">{title}</span>
        <span className="text-[12px] text-muted">{detail}</span>
      </div>
      {button}
    </div>
  );
  const alone = (people?.members.length ?? team.members) === 1;
  return (
    <section aria-label="The team" className={GROUP}>
      {admin &&
        row(
          "Name",
          team.name,
          <Button pill disabled={!!offline} disabledReason={offline ?? undefined} onClick={() => ask("rename")} className={SMALL}>
            Rename…
          </Button>,
        )}
      {row(
        "Report this team",
        "Tell Nuzky about something that should not be shared here",
        <Button pill disabled={!!offline} disabledReason={offline ?? undefined} onClick={() => useTeamHome.setState({ reporting: { team: team.id, item: null, name: team.name } })} className={SMALL}>
          Report…
        </Button>,
      )}
      {row(
        `Leave ${team.name}`,
        "What you added stays with the team. Your videos stay with you.",
        <Button pill disabled={!!offline || !people || alone} disabledReason={offline ?? (alone ? "You're the only one here. Close the team instead." : "Loading the people")} onClick={() => ask("leave")} className={SMALL}>
          Leave…
        </Button>,
      )}
      {admin &&
        row(
          "Close the team",
          alone ? "Deletes everything shared here" : `Deletes everything shared here, for all ${team.members} people`,
          <Button pill variant="danger" disabled={!!offline} disabledReason={offline ?? undefined} onClick={() => ask("close")} className={SMALL}>
            Close…
          </Button>,
        )}
    </section>
  );
}

// --- Storage ------------------------------------------------------------------------------------

const GROUPS: [string, TeamItemKind[]][] = [
  ["Templates", ["template"]],
  ["Music and sounds", ["sound"]],
  ["Images", ["image"]],
  ["Fonts and filters", ["font", "lut"]],
];

export function StorageCard({ view: { team, sync } }: { view: TeamView }) {
  const items = useTeams((s) => s.items[team.id]);
  const kept = useRef<TeamStorage | null>(null);
  const { value } = useAnswer(`${team.id}:${team.usedBytes}:${team.seq}:${sync.waiting}:${items?.length}`, () => asAccount((account) => api.teamStorage(account, team.id)));
  useEffect(() => {
    kept.current = value ?? kept.current;
  }, [value]);
  const storage = value ?? kept.current;
  if (!storage) return <div aria-busy className="skeleton h-40 rounded-lg" />;
  const share = Math.min(1, storage.usedBytes / storage.limitBytes);
  const full = share > 0.97;
  const rows: [string, number][] = [
    ...GROUPS.map(([label, kinds]): [string, number] => [label, storage.kinds.filter((of) => kinds.includes(of.kind)).reduce((sum, of) => sum + of.bytes, 0)]),
    ["Earlier versions", storage.earlierBytes],
    ["Trash", storage.trashBytes],
  ];
  return (
    <section aria-label="Storage" className="flex flex-col">
      <h2 className="text-[13px] font-semibold text-fg">Storage</h2>
      <p className="tabular mt-1.5 text-[12px] text-muted">
        <span className="text-[20px] font-semibold text-fg">{teamSize(storage.usedBytes)}</span> of {teamSize(storage.limitBytes)} used
      </p>
      <div role="meter" aria-label="Used storage" aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(share * 100)} className="mt-2.5 mb-2 h-1 overflow-hidden rounded-full bg-white/10">
        <div className={`h-full rounded-full ${full ? "bg-warn" : "bg-accent"}`} style={{ width: `${storage.usedBytes > 0 ? Math.max(1, share * 100) : 0}%` }} />
      </div>
      <dl className="text-[13px]">
        {rows
          .filter(([label, bytes]) => bytes > 0 || label !== "Earlier versions")
          .map(([label, bytes]) => (
            <div key={label} className="flex h-9 items-center justify-between border-b border-white/[.06]">
              <dt className="text-fg">{label}</dt>
              <dd className="tabular text-muted">{teamSize(bytes)}</dd>
            </div>
          ))}
      </dl>
      {storage.waitingBytes > 0 && <p className="mt-2.5 text-[12px] text-muted">{`${teamSize(storage.waitingBytes)} more waits here to be sent.`}</p>}
      <div className="mt-3.5 flex gap-2">
        <Button pill onClick={() => useTeams.setState({ tab: "trash", item: null })} className={SMALL}>
          Open Trash
        </Button>
        <Button pill onClick={() => useTeams.setState({ tab: "largest", item: null })} className={SMALL}>
          See the largest
        </Button>
      </div>
    </section>
  );
}
