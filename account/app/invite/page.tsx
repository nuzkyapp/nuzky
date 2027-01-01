import { cookies, headers } from "next/headers";
import { redirect } from "next/navigation";
import { AcceptInvite, UseAnotherAccount } from "@/components/team-actions";
import { Note, PrimaryLink, Sheet, TextLink } from "@/components/ui";
import { nextPage } from "@/lib/oauth-query";
import { getServer } from "@/lib/server";
import { INVITE_COOKIE, openedInvite } from "@/lib/team-web";
import { isAccountBlocked } from "@/lib/teams";

export default async function InvitePage() {
  const invite = await openedInvite();
  const { auth, teams } = await getServer();
  const session = await auth.api.getSession({ headers: await headers() });
  if (!invite) {
    const joined = session && teams.invites.joined((await cookies()).get(INVITE_COOKIE)?.value, session.user.id);
    if (joined) redirect(`/invite/joined?team=${joined.team}`);
    return (
      <Sheet title="This invitation no longer works">
        <Note>It was used already, it is older than 7 days, or a newer one was sent. Ask whoever sent it for a new one.</Note>
        <p className="text-center text-xs">
          <TextLink href="/account">Open your account</TextLink>
        </p>
      </Sheet>
    );
  }

  const title = `Join ${invite.team}`;
  const from = `${invite.inviter} invited ${invite.email} to this team. You'll share its logos, music, caption styles and templates.`;
  if (!session)
    return (
      <Sheet title={title}>
        <Note>{from}</Note>
        <PrimaryLink href={nextPage("/sign-in", { invite: true })}>Sign in to join</PrimaryLink>
        <Note>No account yet? You make one on the next page with a code sent to your email.</Note>
      </Sheet>
    );

  const { user } = session;
  const invited = user.emailVerified && user.email.toLowerCase() === invite.email;
  if (isAccountBlocked(teams.database, user.email))
    return (
      <Sheet title={title}>
        <Note>The account {user.email} can&apos;t join teams.</Note>
        <UseAnotherAccount />
      </Sheet>
    );
  if (!invited && teams.invites.isIn(invite.teamId, user.id))
    return (
      <Sheet title={`You're already in ${invite.team}`}>
        <Note>
          You are signed in as {user.email}. This invitation is for {invite.email}.
        </Note>
        <UseAnotherAccount />
      </Sheet>
    );
  return (
    <Sheet title={title}>
      <Note>{from}</Note>
      <AcceptInvite id={invite.id} team={invite.team} invitedEmail={invite.email} accountEmail={user.email} invited={invited} />
      <Note>
        By joining you agree to the{" "}
        <a href="https://nuzky.app/terms" className="underline underline-offset-2">
          terms for teams
        </a>
        .
      </Note>
      <UseAnotherAccount />
    </Sheet>
  );
}
