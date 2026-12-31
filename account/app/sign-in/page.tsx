import { redirect } from "next/navigation";
import { SignInForm } from "@/components/auth-forms";
import { Note, Sheet } from "@/components/ui";
import { readFlow, readSearch, withQuery, type SearchParams } from "@/lib/oauth-query";
import { isProvider, PROVIDERS, signInOptions } from "@/lib/providers";
import { getServer } from "@/lib/server";
import { openedInvite } from "@/lib/team-web";

export default async function SignInPage({ searchParams }: { searchParams: SearchParams }) {
  const search = await readSearch(searchParams);
  const flow = readFlow(search);
  const options = signInOptions((await getServer()).config, flow.phone);
  const invite = flow.invite ? await openedInvite() : null;
  const provider = search.get("provider");
  const failed = search.get("failed");
  if (flow.oauthQuery && !search.has("error") && isProvider(provider) && options[provider])
    redirect(withQuery(`/sign-in/${provider}`, flow.oauthQuery));

  return (
    <Sheet title="Sign in to Nuzky">
      {search.has("deleted") ? <Note>Your Nuzky account is deleted.</Note> : null}
      {invite ? <Note>Sign in or make an account to join {invite.team}.</Note> : null}
      <SignInForm
        flow={flow}
        invited={invite?.email}
        options={options}
        problem={
          search.has("error")
            ? `Signing in ${isProvider(failed) ? `with ${PROVIDERS[failed]} ` : ""}didn't finish. Try again, or use your email.`
            : undefined
        }
      />
    </Sheet>
  );
}
