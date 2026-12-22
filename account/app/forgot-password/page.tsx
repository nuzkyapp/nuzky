import { ResetForm } from "@/components/auth-forms";
import { Sheet } from "@/components/ui";
import { readFlow, readSearch, type SearchParams } from "@/lib/oauth-query";

export default async function ForgotPasswordPage({ searchParams }: { searchParams: SearchParams }) {
  const flow = readFlow(await readSearch(searchParams));
  return (
    <Sheet title="Reset your password">
      <ResetForm flow={flow} />
    </Sheet>
  );
}
