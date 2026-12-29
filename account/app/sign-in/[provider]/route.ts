import { accountPage, fromPhone, nextPage, readFlow } from "@/lib/oauth-query";
import { isProvider, signInOptions } from "@/lib/providers";
import { getServer } from "@/lib/server";

export async function GET(request: Request, { params }: { params: Promise<{ provider: string }> }) {
  const { provider } = await params;
  const search = new URL(request.url).searchParams;
  const flow = readFlow(search);
  const { auth, config } = await getServer();
  if (!isProvider(provider) || !signInOptions(config, fromPhone(search))[provider]) return new Response(null, { status: 404 });
  const signIn = nextPage("/sign-in", flow);
  const started = await auth.api.signInSocial({
    body: {
      provider,
      callbackURL: accountPage(flow.phone),
      errorCallbackURL: `${signIn}${signIn.includes("?") ? "&" : "?"}failed=${provider}`,
      disableRedirect: true,
      ...(flow.oauthQuery ? { oauth_query: flow.oauthQuery } : {}),
    },
    headers: request.headers,
    asResponse: true,
  });
  if (!started.ok) return new Response(null, { status: 303, headers: { location: `/error?error=${provider}` } });
  const { url } = (await started.json()) as { url: string };
  const response = new Response(null, { status: 302, headers: { location: url } });
  for (const cookie of started.headers.getSetCookie()) response.headers.append("set-cookie", cookie);
  return response;
}
