import { redirect } from "next/navigation";
import { SignInForm } from "@/components/auth-forms";
import { Note, Sheet } from "@/components/ui";
import { readFlow, readSearch, withQuery, type SearchParams } from "@/lib/oauth-query";

export default async function SignInPage({ searchParams }: { searchParams: SearchParams }) {
  const search = await readSearch(searchParams);
  const flow = readFlow(search);
  const failed = search.has("error");
  if (flow.oauthQuery && !flow.phone && search.get("provider") === "google" && !failed) redirect(withQuery("/sign-in/google", flow.oauthQuery));

  return (
    <Sheet title="Sign in to Nuzky">
      {search.has("deleted") ? <Note>Your Nuzky account is deleted.</Note> : null}
      <SignInForm
        flow={flow}
        problem={
          !failed
            ? undefined
            : flow.phone
              ? "Signing in didn't finish. Try again."
              : "Signing in with Google didn't finish. Try again, or use your email and password."
        }
      />
    </Sheet>
  );
}
