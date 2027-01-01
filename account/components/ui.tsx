import type { ButtonHTMLAttributes, InputHTMLAttributes, ReactNode } from "react";

export function Sheet({ title, children }: { title: string; children: ReactNode }) {
  return (
    <main className="flex min-h-dvh justify-center px-5 pt-[12vh] pb-10">
      <div className="flex w-full max-w-[300px] flex-col gap-3 wrap-anywhere">
        <Logo />
        <h1 className="text-center text-xl font-semibold">{title}</h1>
        {children}
      </div>
    </main>
  );
}

export function Logo() {
  return (
    <div className="mx-auto mb-0.5 flex size-[34px] items-center justify-center rounded-[9px] bg-fg text-bg" aria-hidden>
      <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.2">
        <circle cx="6" cy="6" r="3" />
        <circle cx="6" cy="18" r="3" />
        <path d="M20 4 8.12 15.88M14.47 14.48 20 20M8.12 8.12 12 12" />
      </svg>
    </div>
  );
}

export function Panel({ id, title, children }: { id?: string; title: string; children: ReactNode }) {
  return (
    <section id={id} className="flex min-w-0 flex-col gap-3 rounded-xl bg-white/5.5 p-4 shadow-[inset_0_0_0_1px_rgb(255_255_255/.06)]">
      <h2 className="text-[13px] font-semibold wrap-anywhere">{title}</h2>
      {children}
    </section>
  );
}

export function Field({ label, hint, ...input }: { label: string; hint?: string } & InputHTMLAttributes<HTMLInputElement>) {
  return (
    <label className="flex flex-col gap-[5px]">
      <span className="text-xs font-medium text-muted">{label}</span>
      <input
        className="h-8 rounded-lg bg-raised px-2.5 text-[13px] pointer-coarse:h-11 pointer-coarse:text-base text-fg shadow-[inset_0_0_0_1px_rgb(255_255_255/.06)] outline-none placeholder:text-subtle focus:shadow-[0_0_0_2px_var(--color-accent)]"
        {...input}
      />
      {hint ? <span className="text-xs text-muted">{hint}</span> : null}
    </label>
  );
}

export const emailField = { label: "Email", type: "email", name: "email", autoComplete: "username", required: true, autoFocus: true };

export const codeField = {
  label: "Code",
  name: "code",
  inputMode: "numeric",
  autoComplete: "one-time-code",
  pattern: "[0-9]{6}",
  required: true,
  autoFocus: true,
} as const;

export const newPasswordField = {
  type: "password",
  autoComplete: "new-password",
  required: true,
  minLength: 10,
  hint: "At least 10 characters.",
};

const buttonBase =
  "inline-flex h-10 pointer-coarse:h-12 w-full items-center justify-center gap-1.5 rounded-lg px-3.5 text-sm whitespace-nowrap active:brightness-90 disabled:opacity-50 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent";

const primary = `${buttonBase} bg-accent-strong font-semibold text-white shadow-[inset_0_1px_0_rgb(255_255_255/.2),0_1px_3px_rgb(0_0_0/.45)]`;

export function PrimaryButton(props: ButtonHTMLAttributes<HTMLButtonElement>) {
  return <button className={primary} {...props} />;
}

export function PrimaryLink({ href, children }: { href: string; children: ReactNode }) {
  return (
    <a href={href} className={primary}>
      {children}
    </a>
  );
}

export function SecondaryButton({ danger, ...props }: { danger?: boolean } & ButtonHTMLAttributes<HTMLButtonElement>) {
  return (
    <button
      className={`${buttonBase} bg-white/9 font-medium shadow-[inset_0_1px_0_rgb(255_255_255/.07),inset_0_0_0_1px_rgb(255_255_255/.07)] ${danger ? "text-danger" : "text-fg"}`}
      {...props}
    />
  );
}

const providerButton =
  "inline-flex h-10 pointer-coarse:h-12 w-full items-center justify-center gap-2.5 rounded-full pr-4 pl-3 text-sm font-medium focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent";

export function AppleButton({ href }: { href: string }) {
  return (
    <a href={href} className={`${providerButton} bg-white text-black [font-family:-apple-system,var(--font-sans)]`}>
      <svg width="18" height="18" viewBox="0 0 24 24" fill="currentColor" aria-hidden>
        <path d="M12.152 6.896c-.948 0-2.415-1.078-3.96-1.04-2.04.027-3.91 1.183-4.961 3.014-2.117 3.675-.546 9.103 1.519 12.09 1.013 1.454 2.208 3.09 3.792 3.039 1.52-.065 2.09-.987 3.935-.987 1.831 0 2.35.987 3.96.948 1.637-.026 2.676-1.48 3.676-2.948 1.156-1.688 1.636-3.325 1.662-3.415-.039-.013-3.182-1.221-3.22-4.857-.026-3.04 2.48-4.494 2.597-4.559-1.429-2.09-3.623-2.324-4.39-2.376-2-.156-3.675 1.09-4.61 1.09zM15.53 3.83c.843-1.012 1.4-2.427 1.245-3.83-1.207.052-2.662.805-3.532 1.818-.78.896-1.454 2.338-1.273 3.714 1.338.104 2.715-.688 3.559-1.701" />
      </svg>
      Continue with Apple
    </a>
  );
}

export function GoogleButton({ href }: { href: string }) {
  return (
    <a
      href={href}
      className={`${providerButton} bg-[#131314] text-[#e3e3e3] shadow-[inset_0_0_0_1px_#8e918f] [font-family:Roboto,var(--font-sans)]`}
    >
      <svg width="18" height="18" viewBox="0 0 48 48" aria-hidden>
        <path
          fill="#EA4335"
          d="M24 9.5c3.54 0 6.71 1.22 9.21 3.6l6.85-6.85C35.9 2.38 30.47 0 24 0 14.62 0 6.51 5.38 2.56 13.22l7.98 6.19C12.43 13.72 17.74 9.5 24 9.5z"
        />
        <path
          fill="#4285F4"
          d="M46.98 24.55c0-1.57-.15-3.09-.38-4.55H24v9.02h12.94c-.58 2.96-2.26 5.48-4.78 7.18l7.73 6c4.51-4.18 7.09-10.36 7.09-17.65z"
        />
        <path
          fill="#FBBC05"
          d="M10.53 28.59c-.48-1.45-.76-2.99-.76-4.59s.27-3.14.76-4.59l-7.98-6.19C.92 16.46 0 20.12 0 24c0 3.88.92 7.54 2.56 10.78l7.97-6.19z"
        />
        <path
          fill="#34A853"
          d="M24 48c6.48 0 11.93-2.13 15.89-5.81l-7.73-6c-2.15 1.45-4.92 2.3-8.16 2.3-6.26 0-11.57-4.22-13.47-9.91l-7.98 6.19C6.51 42.62 14.62 48 24 48z"
        />
      </svg>
      Continue with Google
    </a>
  );
}

export function Or() {
  return (
    <div className="flex items-center gap-2.5 text-xs text-muted before:h-px before:flex-1 before:bg-white/8 after:h-px after:flex-1 after:bg-white/8">
      or
    </div>
  );
}

export function Problem({ children }: { children: ReactNode }) {
  return (
    <p role="alert" className="text-xs leading-[18px] text-danger">
      {children}
    </p>
  );
}

export function Note({ children }: { children: ReactNode }) {
  return <p className="text-xs leading-[18px] text-muted">{children}</p>;
}

export function TextLink({ href, children }: { href: string; children: ReactNode }) {
  return (
    <a href={href} className="pointer-coarse:inline-block pointer-coarse:py-3 text-accent hover:underline focus-visible:underline focus-visible:outline-none">
      {children}
    </a>
  );
}

export function TextButton(props: ButtonHTMLAttributes<HTMLButtonElement>) {
  return (
    <button
      type="button"
      className="pointer-coarse:py-3 text-accent hover:underline focus-visible:underline focus-visible:outline-none"
      {...props}
    />
  );
}
