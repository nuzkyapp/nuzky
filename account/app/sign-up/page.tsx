import { SignUpForm } from "@/components/auth-forms";
import { Sheet } from "@/components/ui";
import { readFlow, readSearch, type SearchParams } from "@/lib/oauth-query";

export default async function SignUpPage({ searchParams }: { searchParams: SearchParams }) {
  const flow = readFlow(await readSearch(searchParams));
  return (
    <Sheet title="Create a Nuzky account">
      <SignUpForm flow={flow} />
    </Sheet>
  );
}
