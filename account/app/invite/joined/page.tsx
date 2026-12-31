import { headers } from "next/headers";
import { redirect } from "next/navigation";
import { Note, PrimaryLink, Sheet, TextLink } from "@/components/ui";
import { readSearch, type SearchParams } from "@/lib/oauth-query";
import { getServer } from "@/lib/server";
import { signInMethods } from "@/lib/sign-in-methods";
import { listTeams } from "@/lib/teams";

const GET_NUZKY = "https://nuzky.app";

export default async function JoinedPage({ searchParams }: { searchParams: SearchParams }) {
  const requestHeaders = await headers();
  const { auth, teams } = await getServer();
  const session = await auth.api.getSession({ headers: requestHeaders });
  const id = (await readSearch(searchParams)).get("team");
  const team = session && listTeams(teams.database, session.user.id).find((one) => one.id === id);
  if (!session || !team) redirect("/account");
  const { methods } = signInMethods(await auth.api.listUserAccounts({ headers: requestHeaders }));
  const onPhone = /iPhone|iPad|Android/.test(requestHeaders.get("user-agent") ?? "");

  return (
    <Sheet title={`You're in ${team.name}`}>
      <Note>
        Now sign in to Nuzky as <span className="break-words text-fg">{session.user.email}</span>, with {methods}. The team appears there by itself.
      </Note>
      {onPhone ? <PrimaryLink href="nuzky://">Open Nuzky</PrimaryLink> : <PrimaryLink href={GET_NUZKY}>Get Nuzky</PrimaryLink>}
      {onPhone ? (
        <p className="text-center text-xs">
          <TextLink href={GET_NUZKY}>Get Nuzky</TextLink>
        </p>
      ) : (
        <Note>Do you have Nuzky already? Open it, and sign in under Settings, Account.</Note>
      )}
    </Sheet>
  );
}
