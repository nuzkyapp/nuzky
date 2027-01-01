"use client";

import { useState, type FormEvent } from "react";
import { explain, post, type Result } from "@/lib/client";
import { nextPage } from "@/lib/oauth-query";
import { codeField, Field, Note, PrimaryButton, Problem, SecondaryButton, TextButton } from "./ui";

/** Runs one request at a time and keeps what went wrong with the last one. */
function useRequest() {
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState("");
  async function run(action: string, body: Record<string, unknown>, done: (result: Extract<Result, { ok: true }>) => void) {
    if (busy) return;
    setBusy(true);
    setProblem("");
    const result = await post(`/api/account/teams/${action}`, body);
    setBusy(false);
    if (result.ok) done(result);
    else setProblem(explain(result));
  }
  return { busy, problem, run };
}

type Invite = { id: string; team: string; invitedEmail: string; accountEmail: string; invited: boolean };

export function AcceptInvite({ id, team, invitedEmail, accountEmail, invited }: Invite) {
  const { busy, problem, run } = useRequest();
  const [sent, setSent] = useState(false);
  const [code, setCode] = useState("");

  const sendCode = () => run("invite-code", { invite: id }, () => setSent(true));
  const accept = () =>
    run("accept", { invite: id, ...(invited ? {} : { code }) }, ({ data }) => window.location.assign(`/invite/joined?team=${data?.team}`));

  if (invited)
    return (
      <>
        <Note>
          You are signed in as <span className="break-words text-fg">{accountEmail}</span>.
        </Note>
        {problem ? <Problem>{problem}</Problem> : null}
        <PrimaryButton disabled={busy} onClick={accept}>
          Join the team
        </PrimaryButton>
      </>
    );
  if (!sent)
    return (
      <>
        <Note>
          You are signed in as <span className="break-words text-fg">{accountEmail}</span>, another address than the invited one. To join {team} with this
          account, confirm that <span className="break-words text-fg">{invitedEmail}</span> is yours too.
        </Note>
        {problem ? <Problem>{problem}</Problem> : null}
        <PrimaryButton disabled={busy} onClick={sendCode}>
          Email me a code
        </PrimaryButton>
      </>
    );
  return (
    <form
      className="flex flex-col gap-3"
      aria-busy={busy}
      onSubmit={(event: FormEvent) => {
        event.preventDefault();
        void accept();
      }}
    >
      <Note>
        We sent a 6-digit code to <span className="break-words text-fg">{invitedEmail}</span>. Enter it to join.
      </Note>
      <Field {...codeField} value={code} onChange={(e) => setCode(e.target.value.replace(/\s/g, ""))} />
      {problem ? <Problem>{problem}</Problem> : null}
      <PrimaryButton type="submit" disabled={busy}>
        Join the team
      </PrimaryButton>
      <p className="text-center text-xs">
        <TextButton disabled={busy} onClick={sendCode}>
          Send a new code
        </TextButton>
      </p>
    </form>
  );
}

export function UseAnotherAccount() {
  return (
    <p className="text-center text-xs">
      <TextButton
        onClick={async () => {
          await post("/api/auth/sign-out");
          window.location.assign(nextPage("/sign-in", { invite: true }));
        }}
      >
        Use another account
      </TextButton>
    </p>
  );
}

export type OwnTeam = {
  id: string;
  name: string;
  role: "admin" | "member";
  /** The other people, when nobody but this account is an admin. */
  heirs: { id: string; name: string; email: string }[] | null;
};

export function TeamRow({ team, email }: { team: OwnTeam; email: string }) {
  const { busy, problem, run } = useRequest();
  const [asking, setAsking] = useState<"leave" | "delete" | null>(null);
  const [heir, setHeir] = useState(team.heirs?.[0]?.id ?? "");
  const reload = () => window.location.reload();
  const { heirs } = team;
  const people = heirs?.length ?? 0;

  return (
    <div className="flex flex-col gap-3 not-first:border-t not-first:border-white/6 not-first:pt-3">
      <div className="flex items-baseline justify-between gap-3">
        <span className="min-w-0 truncate text-[13px] font-medium">{team.name}</span>
        <span className="shrink-0 text-xs text-muted">{heirs ? (people ? "Only admin" : "Only you") : team.role === "admin" ? "Admin" : "Member"}</span>
      </div>
      {asking === null && heirs && people ? (
        <>
          <Note>The team needs an admin. To leave it or delete your account, make somebody else one, or delete the team.</Note>
          <label className="flex flex-col gap-[5px]">
            <span className="text-xs font-medium text-muted">New admin</span>
            <select
              className="h-8 rounded-lg bg-raised px-2.5 text-[13px] pointer-coarse:h-11 pointer-coarse:text-base text-fg shadow-[inset_0_0_0_1px_rgb(255_255_255/.06)] outline-none focus:shadow-[0_0_0_2px_var(--color-accent)]"
              value={heir}
              onChange={(e) => setHeir(e.target.value)}
            >
              {heirs.map((person) => (
                <option key={person.id} value={person.id}>
                  {person.name} ({person.email})
                </option>
              ))}
            </select>
          </label>
          <SecondaryButton disabled={busy} onClick={() => run("hand-over", { team: team.id, member: heir }, reload)}>
            Make admin
          </SecondaryButton>
        </>
      ) : null}
      {asking === "leave" ? (
        <Note>What you added stays with the team, and its library disappears from your Nuzky. To come back, you need a new invitation to {email}.</Note>
      ) : null}
      {asking === "delete" ? (
        <Note>The team, its library and its files are deleted for everyone and can&apos;t be brought back. Projects and videos stay where they are.</Note>
      ) : null}
      {problem ? <Problem>{problem}</Problem> : null}
      {asking === null ? (
        <SecondaryButton danger onClick={() => setAsking(heirs ? "delete" : "leave")}>
          {heirs ? "Delete team…" : "Leave team…"}
        </SecondaryButton>
      ) : (
        <>
          <SecondaryButton danger disabled={busy} onClick={() => run(asking, { team: team.id }, reload)}>
            {asking === "delete" ? "Delete team" : "Leave team"}
          </SecondaryButton>
          <SecondaryButton onClick={() => setAsking(null)}>{asking === "delete" ? "Keep team" : "Stay in team"}</SecondaryButton>
        </>
      )}
    </div>
  );
}
