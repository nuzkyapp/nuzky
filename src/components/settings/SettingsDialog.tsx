import { Fragment, useEffect, useRef, useState, type ComponentType, type KeyboardEvent } from "react";
import { UserRound, X } from "lucide-react";
import { initial, useAccount } from "../../lib/account";
import { actionOf, chordsOf, useKeys } from "../../lib/keys";
import { openPalette } from "../../lib/palette";
import { PANES, PANE_TITLES, closeSettings, useSettings, type Pane } from "../../lib/settings";
import { PANE_ICONS } from "../../lib/settingsIndex";
import { trapTab } from "../ui";
import { AccountPane } from "./AccountPane";
import { AiPane } from "./AiPane";
import { GeneralPane } from "./GeneralPane";
import { KeysPane } from "./KeysPane";
import { ModelsPane } from "./ModelsPane";
import { PluginsPane } from "./PluginsPane";
import { PrivacyPane } from "./PrivacyPane";
import { SoundsPane } from "./SoundsPane";
import { StoragePane } from "./StoragePane";

const BODIES: Record<Pane, ComponentType> = {
  account: AccountPane,
  general: GeneralPane,
  ai: AiPane,
  models: ModelsPane,
  sounds: SoundsPane,
  plugins: PluginsPane,
  keyboard: KeysPane,
  storage: StoragePane,
  privacy: PrivacyPane,
};

const selectorOf = (target: string) => (target.startsWith("key:") ? `[data-action="${target.slice(4)}"]` : `[data-setting="${target}"]`);

export function SettingsDialog() {
  const open = useSettings((s) => s.open);
  return open ? <Dialog /> : null;
}

/** The account at the top of the panes, as macOS shows the Apple Account: who is signed in, or Sign in. */
function AccountTab({ on }: { on: boolean }) {
  const status = useAccount((s) => s.status);
  const signedIn = status?.state === "signedIn" ? status : null;
  return (
    <>
      <span aria-hidden="true" className={`flex h-7 w-7 shrink-0 items-center justify-center rounded-full text-[13px] font-semibold ${signedIn ? "bg-avatar text-white" : "bg-white/[.1] text-muted"}`}>
        {signedIn ? initial(signedIn) : <UserRound size={15} className={on ? "text-fg" : undefined} />}
      </span>
      <span className="flex min-w-0 flex-col gap-px" title={signedIn ? [signedIn.name, signedIn.email].filter(Boolean).join("\n") : undefined}>
        <span className={`truncate text-[13px] leading-4 font-semibold ${on ? "text-fg" : "text-fg/[.87]"}`}>{signedIn ? "Account" : "Sign in"}</span>
        <span className="truncate text-[11px] leading-[13px] font-normal text-muted">{signedIn ? signedIn.email : "Nuzky account"}</span>
      </span>
    </>
  );
}

function Dialog() {
  const asked = useSettings((s) => s.pane);
  const pane = PANES.includes(asked) ? asked : "general";
  const target = useSettings((s) => s.target);
  useKeys();
  const dialog = useRef<HTMLDivElement>(null);
  const body = useRef<HTMLDivElement>(null);
  const Body = BODIES[pane];
  const [keyed, setKeyed] = useState(false);

  useEffect(() => {
    const opener = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    // The pane list takes the keyboard, so the arrows move between panes at once.
    dialog.current?.querySelector<HTMLElement>("[role=tab][aria-selected=true]")?.focus();
    // A button that goes away, such as Cancel once a sign-in ends, leaves the keyboard on the page; Esc still closes.
    const onKey = (e: globalThis.KeyboardEvent) => {
      if (e.key !== "Escape" || document.activeElement !== document.body) return;
      e.stopPropagation();
      closeSettings();
    };
    window.addEventListener("keydown", onKey, true);
    return () => {
      window.removeEventListener("keydown", onKey, true);
      opener?.focus();
    };
  }, []);

  // A row asked for, by the palette or by a button elsewhere, scrolls into view and lights up for a moment once it shows.
  useEffect(() => {
    if (!target) return;
    let tries = 0;
    let timer = 0;
    const find = () => {
      const row = body.current?.querySelector<HTMLElement>(selectorOf(target));
      if (!row) {
        // Some rows show once what they read has loaded.
        if (++tries < 20) timer = window.setTimeout(find, 50);
        return;
      }
      row.scrollIntoView({ block: "nearest" });
      // The keyboard goes to the row's main control; one that shows later takes it from the pane (ChatGptSection).
      const control = row.querySelector<HTMLElement>("[data-autofocus], button:not([aria-disabled=true]), input, [role=switch]");
      (control ?? body.current)?.focus();
      // The same light as a part of Your style that just changed.
      row.classList.remove("changed");
      void row.offsetWidth;
      row.classList.add("changed");
      useSettings.setState({ target: null });
    };
    find();
    return () => window.clearTimeout(timer);
  }, [target, pane]);

  const show = (next: Pane, at: string | null = null) => {
    useSettings.setState({ pane: next, target: at });
    body.current?.scrollTo({ top: 0 });
  };

  const railKeys = (e: KeyboardEvent<HTMLDivElement>) => {
    const i = PANES.indexOf(pane);
    const to = { ArrowUp: i - 1, ArrowDown: i + 1, Home: 0, End: PANES.length - 1 }[e.key];
    if (to === undefined) return;
    e.preventDefault();
    const next = PANES[Math.max(0, Math.min(PANES.length - 1, to))];
    show(next);
    e.currentTarget.querySelector<HTMLElement>(`#settings-tab-${next}`)?.focus();
  };

  return (
    <div
      data-scrim
      data-exit
      className="scrim-in fixed inset-0 z-[100] flex items-center justify-center bg-black/60"
      onPointerDown={(e) => {
        if (e.target !== e.currentTarget) return;
        e.preventDefault();
        closeSettings();
      }}
    >
      <div
        ref={dialog}
        role="dialog"
        aria-modal="true"
        aria-labelledby="settings-title"
        data-settings
        tabIndex={-1}
        onKeyDown={(e) => {
          setKeyed(true);
          // The editor's and the home screen's keys wait while Settings is open; F8 still reaches the toasts.
          if (e.key !== "F8") e.stopPropagation();
          const typing = e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement;
          if (e.key === "Escape") {
            e.preventDefault();
            closeSettings();
          } else if (((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") || (actionOf(chordsOf(e.nativeEvent)) === "projects" && (!typing || e.ctrlKey || e.metaKey || e.altKey))) {
            e.preventDefault();
            closeSettings();
            openPalette();
          } else trapTab(e);
        }}
        className="dialog-in relative mb-[clamp(0px,calc(100vh-648px),40px)] flex h-[600px] max-h-[calc(100vh-48px)] w-[880px] max-w-[calc(100vw-48px)] overflow-hidden rounded-[14px] bg-panel text-fg shadow-[0_1px_3px_rgb(0_0_0/.4),0_24px_64px_rgb(0_0_0/.5)] outline-none after:pointer-events-none after:absolute after:inset-0 after:rounded-[14px] after:border after:border-white/[.12] [&_:focus-visible]:outline-offset-0"
      >
        <div className="flex w-[214px] shrink-0 flex-col border-r border-white/[.05] bg-well px-2 py-3.5">
          <div role="tablist" aria-orientation="vertical" aria-label="Settings" onKeyDown={railKeys} className="-mx-1 -my-1 flex min-h-0 flex-1 flex-col gap-0.5 overflow-y-auto px-1 py-1">
            {PANES.map((id) => {
              const Icon = PANE_ICONS[id];
              const on = id === pane;
              return (
                <Fragment key={id}>
                  <button
                    type="button"
                    role="tab"
                    id={`settings-tab-${id}`}
                    aria-selected={on}
                    aria-controls="settings-panel"
                    tabIndex={on ? 0 : -1}
                    onClick={(e) => {
                      show(id);
                      // WebKit leaves the keyboard where it was on a click, so the ring would stay on the pane before.
                      e.currentTarget.focus();
                    }}
                    className={`flex shrink-0 items-center gap-2.5 rounded-lg text-left text-[13px] transition-colors duration-[120ms] ease-out ${keyed ? "" : "focus-visible:outline-none"} ${id === "account" ? "h-11 px-2" : "h-8 px-2.5"} ${on ? "bg-white/[.1] font-semibold text-fg" : "font-medium text-fg/[.87] hover:bg-white/[.05]"}`}
                  >
                    {id === "account" ? (
                      <AccountTab on={on} />
                    ) : (
                      <>
                        <Icon size={15} className={on ? "text-fg" : "text-fg/80"} />
                        {PANE_TITLES[id]}
                      </>
                    )}
                  </button>
                  {id === "account" && <div aria-hidden="true" className="h-px shrink-0 bg-white/[.06]" />}
                </Fragment>
              );
            })}
          </div>
        </div>
        <div role="tabpanel" id="settings-panel" aria-labelledby={`settings-tab-${pane}`} className="flex min-w-0 flex-1 flex-col">
          <div className="flex items-center justify-between gap-3 px-7 pt-5 pb-4">
            <h2 id="settings-title" className="text-[20px] leading-6 font-semibold tracking-[-0.3px]">
              {PANE_TITLES[pane]}
            </h2>
            <button
              type="button"
              aria-label="Close"
              title="Close (Esc)"
              onClick={closeSettings}
              className="flex h-7 w-7 shrink-0 items-center justify-center rounded-full bg-white/[.05] text-muted transition-colors duration-[120ms] ease-out hover:bg-white/[.1] hover:text-fg"
            >
              <X size={14} />
            </button>
          </div>
          <div ref={body} tabIndex={-1} data-settings-body className="scroll-shown flex min-h-0 flex-1 flex-col overflow-y-auto pb-6 pl-7 pr-[18px] [scrollbar-gutter:stable] outline-none">
            <Body key={pane} />
          </div>
        </div>
      </div>
    </div>
  );
}
