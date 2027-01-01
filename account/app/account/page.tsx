import { headers } from "next/headers";
import { redirect } from "next/navigation";
import { DeleteAccount, PasswordForm, SignOutButton } from "@/components/account-actions";
import { TeamRow, type OwnTeam } from "@/components/team-actions";
import { Logo, Panel } from "@/components/ui";
import { fromPhone, nextPage, readSearch, type SearchParams } from "@/lib/oauth-query";
import { getServer } from "@/lib/server";
import { signInMethods } from "@/lib/sign-in-methods";
import { isAccountBlocked, listMembers, listTeams } from "@/lib/teams";

export default async function AccountPage({ searchParams }: { searchParams: SearchParams }) {
  const phone = fromPhone(await readSearch(searchParams));
  const requestHeaders = await headers();
  const { auth, teams } = await getServer();
  const session = await auth.api.getSession({ headers: requestHeaders });
  if (!session) redirect(nextPage("/sign-in", { phone }));
  const accounts = await auth.api.listUserAccounts({ headers: requestHeaders });
  const { hasPassword, methods } = signInMethods(accounts);
  const { user } = session;
  const ownTeams = listTeams(teams.database, user.id).map(({ id, name, role }): OwnTeam => {
    const others = listMembers(teams.database, user.id, id).filter((member) => !member.me && !isAccountBlocked(teams.database, member.email));
    const onlyAdmin = role === "admin" && !others.some((member) => member.role === "admin");
    return { id, name, role, heirs: onlyAdmin ? others.map((other) => ({ id: other.id, name: other.name, email: other.email })) : null };
  });
  const named = (some: OwnTeam[]) => some.map(({ name }) => name);

  return (
    <main className="flex min-h-dvh justify-center px-5 pt-[10vh] pb-10">
      <div className="flex w-full max-w-[360px] flex-col gap-3">
        <Logo />
        <h1 className="mb-2 text-center text-xl font-semibold">Nuzky account</h1>
        <div className="flex items-center gap-3 rounded-xl bg-white/5.5 px-4 py-3 shadow-[inset_0_0_0_1px_rgb(255_255_255/.06)]">
          <div className="flex size-10 shrink-0 items-center justify-center rounded-full bg-[#3a3a40] text-base font-semibold" aria-hidden>
            {(user.name || user.email).slice(0, 1).toUpperCase()}
          </div>
          <div className="flex min-w-0 flex-col gap-0.5">
            <span className="truncate text-[13px] font-medium">{user.name || user.email}</span>
            {user.name ? <span className="truncate text-xs text-muted">{user.email}</span> : null}
            <span className="text-xs text-muted">Signs in with {methods}</span>
          </div>
        </div>
        <Panel title={hasPassword ? "Change password" : "Password"}>
          <PasswordForm email={user.email} hasPassword={hasPassword} />
        </Panel>
        {ownTeams.length ? (
          <Panel id="teams" title="Teams">
            {ownTeams.map((team) => (
              <TeamRow key={team.id} team={team} email={user.email} />
            ))}
          </Panel>
        ) : null}
        <Panel title={phone ? "This page" : "This browser"}>
          <SignOutButton phone={phone} />
        </Panel>
        <Panel id="delete" title="Delete account">
          <DeleteAccount
            phone={phone}
            onlyAdminOf={named(ownTeams.filter(({ heirs }) => heirs?.length))}
            deletedWith={named(ownTeams.filter(({ heirs }) => heirs?.length === 0))}
          />
        </Panel>
      </div>
    </main>
  );
}
