"use client";

import { useState, type FormEvent, type ReactNode } from "react";
import { continueTo, explain, post, type Failure, type Result } from "@/lib/client";
import { nextPage, signedInPage, type Flow } from "@/lib/oauth-query";
import type { Provider } from "@/lib/providers";
import {
  AppleButton,
  codeField,
  emailField,
  Field,
  GoogleButton,
  newPasswordField,
  Note,
  Or,
  PrimaryButton,
  Problem,
  TextButton,
  TextLink,
} from "./ui";

function oauth({ oauthQuery }: Flow) {
  return oauthQuery ? { oauth_query: oauthQuery } : {};
}

function Form({ onSubmit, children }: { onSubmit: () => Promise<void>; children: ReactNode }) {
  const [busy, setBusy] = useState(false);
  async function submit(event: FormEvent) {
    event.preventDefault();
    if (busy) return;
    setBusy(true);
    try {
      await onSubmit();
    } finally {
      setBusy(false);
    }
  }
  return (
    <form onSubmit={submit} className="flex flex-col gap-3" aria-busy={busy}>
      <fieldset disabled={busy} className="contents">
        {children}
      </fieldset>
    </form>
  );
}

type Step = "email" | "password" | "code" | "confirm";

type SignInProps = { flow: Flow; options: Record<Provider, boolean>; problem?: string; invited?: string };

/** `invited` is the address an invitation to a team was sent to, already filled in. */
export function SignInForm({ flow, options, problem: initialProblem, invited = "" }: SignInProps) {
  const [step, setStep] = useState<Step>("email");
  const [email, setEmail] = useState(invited);
  const [password, setPassword] = useState("");
  const [problem, setProblem] = useState(initialProblem ?? "");

  const sendCode = () => post("/api/auth/email-otp/send-verification-otp", { email, type: "sign-in" });
  const signInWithPassword = () => post("/api/auth/sign-in/email", { email, password, ...oauth(flow) });

  function show(next: Step) {
    setProblem("");
    setStep(next);
  }

  if (step === "code" || step === "confirm")
    return (
      <CodeStep
        email={email}
        flow={flow}
        verify={(otp) => post(step === "code" ? "/api/auth/sign-in/email-otp" : "/api/auth/email-otp/verify-email", { email, otp, ...oauth(flow) })}
        sendAgain={step === "code" ? sendCode : signInWithPassword}
        back={() => show("email")}
      />
    );

  const withPassword = step === "password";
  return (
    <>
      {options.apple || options.google ? (
        <>
          <div className="mt-1.5 flex flex-col gap-2.5">
            {options.apple ? <AppleButton href={nextPage("/sign-in/apple", flow)} /> : null}
            {options.google ? <GoogleButton href={nextPage("/sign-in/google", flow)} /> : null}
          </div>
          <Or />
        </>
      ) : null}
      <Form
        onSubmit={async () => {
          setProblem("");
          const result = await (withPassword ? signInWithPassword() : sendCode());
          if (result.ok) return withPassword ? continueTo(result.data, signedInPage(flow)) : setStep("code");
          if (result.code === "EMAIL_NOT_VERIFIED") return setStep("confirm");
          setProblem(explain(result));
        }}
      >
        <Field key={step} {...emailField} autoFocus={!withPassword || !email} value={email} onChange={(e) => setEmail(e.target.value)} />
        {withPassword ? (
          <Field
            label="Password"
            type="password"
            name="password"
            autoComplete="current-password"
            required
            autoFocus={email !== ""}
            value={password}
            onChange={(e) => setPassword(e.target.value)}
          />
        ) : null}
        {problem ? <Problem>{problem}</Problem> : null}
        <PrimaryButton type="submit">{withPassword ? "Sign in" : "Email me a code"}</PrimaryButton>
        {withPassword ? (
          <div className="flex justify-between text-xs">
            <TextLink href={nextPage("/forgot-password", flow)}>Forgot password?</TextLink>
            <TextButton onClick={() => show("email")}>Email me a code instead</TextButton>
          </div>
        ) : (
          <>
            <Note>New here? The code creates your account.</Note>
            <div className="flex justify-between text-xs">
              <TextButton onClick={() => show("password")}>Use a password instead</TextButton>
              <TextLink href={nextPage("/forgot-password", flow)}>Forgot password?</TextLink>
            </div>
          </>
        )}
      </Form>
    </>
  );
}

function CodeStep({
  email,
  flow,
  verify,
  sendAgain,
  back,
}: {
  email: string;
  flow: Flow;
  verify: (code: string) => Promise<Result>;
  sendAgain: () => Promise<Result>;
  back: () => void;
}) {
  const [code, setCode] = useState("");
  const [problem, setProblem] = useState("");
  const [note, setNote] = useState("");

  return (
    <Form
      onSubmit={async () => {
        setProblem("");
        setNote("");
        const result = await verify(code);
        if (result.ok) return continueTo(result.data, signedInPage(flow));
        setProblem(explain(result));
      }}
    >
      <Note>
        We sent a 6-digit code to <span className="break-words text-fg">{email}</span>. Enter it to finish.
      </Note>
      <Field {...codeField} value={code} onChange={(e) => setCode(e.target.value.replace(/\s/g, ""))} />
      {problem ? <Problem>{problem}</Problem> : null}
      {note ? <Note>{note}</Note> : null}
      <PrimaryButton type="submit">Continue</PrimaryButton>
      <div className="flex justify-between text-xs">
        <TextButton
          onClick={async () => {
            setProblem("");
            setNote("");
            const result = await sendAgain();
            if (!result.ok && result.code !== "EMAIL_NOT_VERIFIED") return setProblem(explain(result));
            setCode("");
            setNote(`We sent a new code to ${email}.`);
          }}
        >
          Send a new code
        </TextButton>
        <TextButton onClick={back}>Use another email</TextButton>
      </div>
    </Form>
  );
}

export function ResetForm({ flow }: { flow: Flow }) {
  const [email, setEmail] = useState("");
  const [code, setCode] = useState("");
  const [password, setPassword] = useState("");
  const [problem, setProblem] = useState("");
  const [sent, setSent] = useState(false);

  function fail(result: Failure) {
    setProblem(explain(result));
  }

  if (!sent) {
    return (
      <Form
        onSubmit={async () => {
          setProblem("");
          const result = await post("/api/auth/email-otp/request-password-reset", { email });
          if (result.ok) return setSent(true);
          fail(result);
        }}
      >
        <Note>We'll email you a code to set a new password.</Note>
        <Field {...emailField} value={email} onChange={(e) => setEmail(e.target.value)} />
        {problem ? <Problem>{problem}</Problem> : null}
        <PrimaryButton type="submit">Send code</PrimaryButton>
        <p className="text-center text-xs">
          <TextLink href={nextPage("/sign-in", flow)}>Back to sign in</TextLink>
        </p>
      </Form>
    );
  }

  return (
    <Form
      onSubmit={async () => {
        setProblem("");
        const reset = await post("/api/auth/email-otp/reset-password", { email, otp: code.trim(), password });
        if (!reset.ok) return fail(reset);
        const signedIn = await post("/api/auth/sign-in/email", { email, password, ...oauth(flow) });
        continueTo(signedIn.ok ? signedIn.data : null, signedIn.ok ? signedInPage(flow) : nextPage("/sign-in", flow));
      }}
    >
      <Note>
        If <span className="text-fg">{email}</span> has a Nuzky account, we sent it a 6-digit code. Enter it and choose a new password.
      </Note>
      <Field {...codeField} value={code} onChange={(e) => setCode(e.target.value.replace(/\s/g, ""))} />
      <Field label="New password" name="password" {...newPasswordField} value={password} onChange={(e) => setPassword(e.target.value)} />
      {problem ? <Problem>{problem}</Problem> : null}
      <PrimaryButton type="submit">Set password and sign in</PrimaryButton>
      <p className="text-center text-xs">
        <TextLink href={nextPage("/sign-in", flow)}>Back to sign in</TextLink>
      </p>
    </Form>
  );
}
