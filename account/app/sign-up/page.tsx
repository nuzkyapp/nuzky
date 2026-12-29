import { redirect } from "next/navigation";
import { readSearch, withQuery, type SearchParams } from "@/lib/oauth-query";

export default async function SignUpPage({ searchParams }: { searchParams: SearchParams }) {
  redirect(withQuery("/sign-in", (await readSearch(searchParams)).toString()));
}
