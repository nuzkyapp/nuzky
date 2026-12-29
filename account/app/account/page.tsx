import { headers } from "next/headers";
import { redirect } from "next/navigation";
import { DeleteAccount, PasswordForm, SignOutButton } from "@/components/account-actions";
import { Logo, Panel } from "@/components/ui";
import { fromPhone, nextPage, readSearch, type SearchParams } from "@/lib/oauth-query";
import { isProvider, PROVIDERS } from "@/lib/providers";
import { getAuth } from "@/lib/server";

export default async function AccountPage({ searchParams }: { searchParams: SearchParams }) {
  const phone = fromPhone(await readSearch(searchParams));
  const requestHeaders = await headers();
  const auth = await getAuth();
  const session = await auth.api.getSession({ headers: requestHeaders });
  if (!session) redirect(nextPage("/sign-in", { oauthQuery: null, phone }));
  const accounts = await auth.api.listUserAccounts({ headers: requestHeaders });
  const hasPassword = accounts.some((account) => account.providerId === "credential");
  const { user } = session;
  const linked = accounts.map((account) => account.providerId).filter(isProvider).map((provider) => PROVIDERS[provider]);
  const methods = new Intl.ListFormat("en", { type: "disjunction" }).format([...linked, "an emailed code", ...(hasPassword ? ["a password"] : [])]);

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
        <Panel title={phone ? "This page" : "This browser"}>
          <SignOutButton phone={phone} />
        </Panel>
        <Panel id="delete" title="Delete account">
          <DeleteAccount phone={phone} />
        </Panel>
      </div>
    </main>
  );
}
