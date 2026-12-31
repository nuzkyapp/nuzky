"use client";

import { useState, type FormEvent } from "react";
import { explain, post } from "@/lib/client";
import { nextPage } from "@/lib/oauth-query";
import { Field, newPasswordField, Note, PrimaryButton, Problem, SecondaryButton } from "./ui";

export function PasswordForm({ email, hasPassword }: { email: string; hasPassword: boolean }) {
  const [current, setCurrent] = useState("");
  const [next, setNext] = useState("");
  const [problem, setProblem] = useState("");
  const [done, setDone] = useState("");
  const [busy, setBusy] = useState(false);

  async function submit(event: FormEvent) {
    event.preventDefault();
    setProblem("");
    setDone("");
    setBusy(true);
    const result = hasPassword
      ? await post("/api/auth/change-password", { currentPassword: current, newPassword: next, revokeOtherSessions: true })
      : await post("/api/account/set-password", { newPassword: next });
    setBusy(false);
    if (!result.ok) return setProblem(explain(result));
    setCurrent("");
    setNext("");
    if (!hasPassword) return window.location.reload();
    setDone("Password changed. Other browsers are signed out.");
  }

  return (
    <form onSubmit={submit} className="flex flex-col gap-3">
      <fieldset disabled={busy} className="contents">
        <input type="email" name="email" autoComplete="username" value={email} readOnly hidden />
        {hasPassword ? (
          <Field
            label="Current password"
            type="password"
            autoComplete="current-password"
            required
            value={current}
            onChange={(e) => setCurrent(e.target.value)}
          />
        ) : (
          <Note>You don&apos;t need one: we can always email you a code. Set a password to also sign in with it.</Note>
        )}
        <Field label="New password" {...newPasswordField} value={next} onChange={(e) => setNext(e.target.value)} />
        {problem ? <Problem>{problem}</Problem> : null}
        {done ? <Note>{done}</Note> : null}
        <SecondaryButton type="submit">{hasPassword ? "Change password" : "Set password"}</SecondaryButton>
      </fieldset>
    </form>
  );
}

export function SignOutButton({ phone }: { phone: boolean }) {
  const [busy, setBusy] = useState(false);
  return (
    <SecondaryButton
      disabled={busy}
      onClick={async () => {
        setBusy(true);
        await post("/api/auth/sign-out");
        window.location.assign(nextPage("/sign-in", { phone }));
      }}
    >
      Sign out of this {phone ? "page" : "browser"}
    </SecondaryButton>
  );
}

function list(names: string[]): string {
  return new Intl.ListFormat("en").format(names);
}

/** `onlyAdminOf` are the teams with other people that need another admin first, `deletedWith` the ones nobody else is in. */
export function DeleteAccount({ phone, onlyAdminOf, deletedWith }: { phone: boolean; onlyAdminOf: string[]; deletedWith: string[] }) {
  const signIn = nextPage("/sign-in", { phone });
  const [confirming, setConfirming] = useState(false);
  const [problem, setProblem] = useState("");
  const [needsSignIn, setNeedsSignIn] = useState(false);
  const [busy, setBusy] = useState(false);

  if (onlyAdminOf.length)
    return (
      <Note>
        You&apos;re the only admin of <span className="wrap-anywhere">{list(onlyAdminOf)}</span>, and other people are in it. Under Teams above, make somebody else an admin or delete the team, then you
        can delete your account.
      </Note>
    );

  if (!confirming) {
    return (
      <SecondaryButton danger onClick={() => setConfirming(true)}>
        Delete account…
      </SecondaryButton>
    );
  }

  return (
    <div className="flex flex-col gap-3">
      <Note>
        Nuzky signs out on every computer and phone, and the account can&apos;t be brought back. Your videos and projects stay where they are.
      </Note>
      {deletedWith.length ? <Note>Nobody else is in <span className="wrap-anywhere">{list(deletedWith)}</span>, so it is deleted too, with its library and files.</Note> : null}
      {problem ? <Problem>{problem}</Problem> : null}
      {needsSignIn ? (
        <PrimaryButton onClick={() => window.location.assign(signIn)}>Sign in again</PrimaryButton>
      ) : (
        <SecondaryButton
          danger
          disabled={busy}
          onClick={async () => {
            setBusy(true);
            setProblem("");
            const result = await post("/api/auth/delete-user");
            setBusy(false);
            if (result.ok) return window.location.assign(phone ? `${signIn}&deleted=1` : `${signIn}?deleted=1`);
            if (result.code === "SESSION_EXPIRED") {
              setNeedsSignIn(true);
              return setProblem("For your safety, sign in again, then delete the account.");
            }
            setProblem(explain(result));
          }}
        >
          Delete account
        </SecondaryButton>
      )}
      <SecondaryButton onClick={() => setConfirming(false)}>Keep account</SecondaryButton>
    </div>
  );
}
