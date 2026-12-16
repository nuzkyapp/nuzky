import { Fragment, useEffect, useRef, type ComponentType, type KeyboardEvent } from "react";
import { UserRound, X } from "lucide-react";
import { initial, useAccount } from "../../lib/account";
import { actionOf, chordsOf, useKeys } from "../../lib/keys";
import { openPalette } from "../../lib/palette";
import { PANES, PANE_TITLES, closeSettings, useSettings, type Pane } from "../../lib/settings";
import { PANE_ICONS } from "../../lib/settingsIndex";
import { IconButton, trapTab } from "../ui";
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
      <span
        aria-hidden="true"
        className={`flex h-[30px] w-[30px] shrink-0 items-center justify-center rounded-full text-[13px] font-semibold ${signedIn ? "bg-white/[.14] text-fg" : "bg-white/[.1] text-muted"}`}
      >
        {signedIn ? initial(signedIn) : <UserRound size={16} className={on ? "text-accent" : undefined} />}
      </span>
      <span className="flex min-w-0 flex-col" title={signedIn ? [signedIn.name, signedIn.email].filter(Boolean).join("\n") : undefined}>
        <span className="truncate text-[13px] leading-4 font-medium">{signedIn ? (signedIn.name ?? signedIn.email) : "Sign in"}</span>
        <span className="truncate text-[11px] leading-[14px] font-normal text-muted">{signedIn?.name ? signedIn.email : "Nuzky account"}</span>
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
      className="scrim-in fixed inset-0 z-[100] flex items-center justify-center bg-black/55"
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
          // The editor's and the home screen's keys wait while Settings is open; F8 still reaches the toasts.
          if (e.key !== "F8") e.stopPropagation();
          const typing = e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement;
          if (e.key === "Escape") {
            e.preventDefault();
            closeSettings();
          } else if (((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") || (actionOf(chordsOf(e.nativeEvent)) === "projects" && (!typing || e.ctrlKey || e.metaKey || e.altKey))) {
            // The palette searches every setting, so its key leaves Settings for it.
            e.preventDefault();
            closeSettings();
            openPalette();
          } else trapTab(e);
        }}
        className="dialog-in overlay overlay-solid flex h-[640px] max-h-[calc(100vh-48px)] w-[880px] max-w-[calc(100vw-48px)] overflow-hidden rounded-[20px] text-fg outline-none"
      >
        <div className="flex w-[220px] shrink-0 flex-col border-r border-white/[.06] bg-black/[.12] p-3 pt-4">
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
                    className={`flex shrink-0 items-center text-left text-[13px] transition-colors duration-[120ms] ease-out ${id === "account" ? "h-11 gap-2 rounded-[10px] px-2" : "h-8 gap-2.5 rounded-lg px-2.5"} ${on ? "bg-white/[.1] font-medium text-fg" : "text-fg hover:bg-white/[.05]"} ${id === "storage" ? "mt-3" : ""}`}
                  >
                    {id === "account" ? (
                      <AccountTab on={on} />
                    ) : (
                      <>
                        <Icon size={16} className={on ? "text-accent" : "text-muted"} />
                        {PANE_TITLES[id]}
                      </>
                    )}
                  </button>
                  {id === "account" && <div aria-hidden="true" className="mx-2 my-1.5 h-px shrink-0 bg-white/[.06]" />}
                </Fragment>
              );
            })}
          </div>
        </div>
        <div role="tabpanel" id="settings-panel" aria-labelledby={`settings-tab-${pane}`} className="flex min-w-0 flex-1 flex-col">
          <div className="flex items-center justify-between gap-3 px-6 pt-5 pb-4">
            <h2 id="settings-title" className="text-[17px] font-semibold leading-[22px] tracking-[-0.025em]">
              {PANE_TITLES[pane]}
            </h2>
            <IconButton round label="Close" onClick={closeSettings} className="h-7 w-7 bg-white/[.07]">
              <X size={15} />
            </IconButton>
          </div>
          <div ref={body} tabIndex={-1} data-settings-body className="scroll-shown flex min-h-0 flex-1 flex-col overflow-y-auto pb-6 pl-6 pr-3.5 [scrollbar-gutter:stable] outline-none">
            <Body key={pane} />
          </div>
        </div>
      </div>
    </div>
  );
}
