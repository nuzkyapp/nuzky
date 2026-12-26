import { useState, type MouseEvent } from "react";
import { CircleArrowDown, Loader2, RotateCw } from "lucide-react";
import { useWindowSize } from "../lib/dock";
import { openSettings } from "../lib/settings";
import { cancelUpdate, checkForUpdates, chooseEarlier, downloadUpdate, earlierVersions, installUpdate, restartBlocker, restartToUpdate, stay, useRestartBlocker, useUpdates, waitFor } from "../lib/updates";
import { hasNotes, openWhatsNew, unread, useWhatsNew } from "../lib/whatsNew";
import { Button, IconButton, Menu, type MenuEntry } from "./ui";

type ShowMenu = (items: MenuEntry[], at: { x: number; y: number; above?: boolean }, label: string, keyboard: boolean) => void;

/** Updating when there is something newer (or its download where this copy can't), stopping its download or restarting into it; what's new in it and in this version; a check now; going back to an earlier version; the automatic check in Settings. */
function updateMenu(): MenuEntry[] {
  const { version, latest, canInstall, checking, install, back } = useUpdates.getState();
  const blocked = restartBlocker();
  const news: MenuEntry[] = latest ? [{ label: `What's new in Nuzky ${latest}…`, run: downloadUpdate }] : [];
  const update: MenuEntry[] = install
    ? [
        install.stage === "downloading"
          ? { label: "Stop downloading", run: cancelUpdate }
          : { label: blocked ? waitFor(blocked) : back ? "Restart to go back" : "Restart to update", icon: <RotateCw size={15} />, disabled: blocked && `${waitFor(blocked)}.`, run: () => void restartToUpdate() },
        ...(back && install.stage === "ready" ? [{ label: `Stay on Nuzky ${version}`, run: stay }] : []),
        ...news,
        "separator",
      ]
    : !latest
      ? []
      : !canInstall
        ? [{ label: `Download Nuzky ${latest}…`, icon: <CircleArrowDown size={15} />, run: downloadUpdate }, "separator"]
        : [{ label: `Update to Nuzky ${latest}`, icon: <CircleArrowDown size={15} />, run: () => void installUpdate() }, ...news, "separator"];
  const installing = install?.stage === "downloading" ? `${back ? `Nuzky ${back}` : "The update"} is downloading.` : install ? `Nuzky ${back ?? latest} is ready to install.` : null;
  const busy = checking ? "Checking for updates…" : installing;
  const earlier: MenuEntry[] = earlierVersions().length ? [{ label: "Go back to an earlier version…", disabled: installing, run: () => void chooseEarlier() }] : [];
  const notes: MenuEntry[] = hasNotes(version) ? [{ label: "What's new in this version…", run: openWhatsNew }] : [];
  return [...update, ...notes, { label: "Check for updates", disabled: busy, run: () => void checkForUpdates(true) }, ...earlier, { label: "Update settings…", run: () => openSettings("general", "auto-update") }];
}

export function VersionRow({ showMenu }: { showMenu: ShowMenu }) {
  const { version, enabled, latest, checking, install, canInstall, back } = useUpdates();
  const target = back ?? latest;
  const blocked = useRestartBlocker();
  const news = useWhatsNew((s) => unread(s.since, s.version).length > 0);
  if (!version) return null;
  if (!enabled)
    return (
      <div className="relative">
        <p className={`flex h-8 items-center pl-2.5 text-[12px] text-muted ${news ? "pr-[88px]" : "pr-2.5"}`}>Nuzky {version}</p>
        {news && <WhatsNewButton />}
      </div>
    );

  const card = "rounded-[10px] border border-white/[.06] bg-white/[.03]";
  // Installing takes a moment and offers nothing to choose.
  if (install?.stage === "installing")
    return (
      <p data-version role="status" className={`flex items-center gap-2 p-3 text-[13px] font-semibold text-fg ${card}`}>
        <Loader2 size={15} className="shrink-0 animate-spin text-accent" /> {back ? `Installing ${back}…` : "Installing update…"}
      </p>
    );

  const open = (e: MouseEvent<HTMLButtonElement>) => {
    const r = e.currentTarget.getBoundingClientRect();
    showMenu(updateMenu(), { x: r.left, y: r.top - 6, above: true }, "Updates", e.detail === 0);
  };
  const found = !!target && (checking !== "manual" || !!install);
  const downloading = install?.stage === "downloading" ? install : null;
  const plain = !install && checking !== "manual" && !found;
  const next = downloading
    ? null
    : install
      ? blocked
        ? null
        : { line: "Restarts once no export or AI run is going.", label: back ? "Restart to go back" : "Restart to update", run: () => void restartToUpdate() }
      : found
        ? canInstall
          ? { line: `You have ${version}.`, label: "Update", run: () => void installUpdate() }
          : { line: `You have ${version}.`, label: "Download…", run: downloadUpdate }
        : null;

  return (
    <div className={`relative ${found ? `${card} flex flex-col items-start gap-2 p-3` : ""}`}>
      <button
        type="button"
        data-version
        aria-haspopup="menu"
        title={install ? `Nuzky ${target}` : latest ? `Nuzky ${latest} is available. You have ${version}.` : "Updates"}
        onClick={open}
        className={`flex w-full shrink-0 items-center text-left text-[13px] transition-colors duration-[120ms] ease-out ${
          found ? "-m-1 w-[calc(100%+8px)] gap-2 rounded-md p-1 hover:bg-white/[.05]" : "h-8 gap-2.5 rounded-lg pl-2.5 hover:bg-white/[.05]"
        } ${downloading ? "pr-[52px]" : plain && news ? "pr-[88px]" : found ? "" : "pr-2.5"}`}
      >
        {downloading ? (
          <>
            {downloading.percent === null && <Loader2 size={15} className="shrink-0 animate-spin text-accent" />}
            <span className="flex min-w-0 flex-1 items-baseline gap-1.5" role="status">
              <span className="min-w-0 truncate font-semibold text-fg">Downloading</span>
              {downloading.percent !== null && <span className="tabular shrink-0 text-[12px] font-medium text-accent">{downloading.percent}%</span>}
            </span>
          </>
        ) : install ? (
          <>
            <CircleArrowDown size={15} className={`my-0.5 shrink-0 self-start ${blocked ? "text-muted" : "text-accent"}`} />
            <span className={`min-w-0 flex-1 font-semibold ${blocked ? "text-muted" : "text-fg"}`}>{blocked ? waitFor(blocked) : `Nuzky ${target} is ready`}</span>
          </>
        ) : checking === "manual" ? (
          <>
            <Loader2 size={16} className="shrink-0 animate-spin text-muted" />
            <span className="min-w-0 flex-1 truncate text-muted">Checking for updates…</span>
          </>
        ) : found ? (
          <>
            <CircleArrowDown size={15} className="my-0.5 shrink-0 self-start text-accent" />
            <span className="min-w-0 flex-1 font-semibold text-fg">{`Nuzky ${latest} is available`}</span>
          </>
        ) : (
          <span className="min-w-0 flex-1 truncate text-[12px] text-muted">Nuzky {version}</span>
        )}
      </button>
      {downloading && (
        <Button pill title={back ? `Stop downloading Nuzky ${back}` : "Stop downloading the update"} onClick={cancelUpdate} className="absolute top-1/2 right-3 h-[26px] -translate-y-1/2 px-[11px] text-[12px] font-semibold">
          Stop
        </Button>
      )}
      {next && (
        <>
          <p className="text-[12px] leading-[1.4] text-muted">{next.line}</p>
          <button
            type="button"
            onClick={next.run}
            className="flex h-[26px] items-center rounded-full bg-white/[.09] px-[11px] text-[12px] font-semibold whitespace-nowrap text-fg transition-colors duration-[120ms] ease-out hover:bg-white/[.14] active:brightness-90"
          >
            {next.label}
          </button>
        </>
      )}
      {plain && news && <WhatsNewButton />}
    </div>
  );
}

/** Beside the version until the notes of the versions since the last one were read; an accent text action, as a toast's. */
function WhatsNewButton() {
  const version = useWhatsNew((s) => s.version);
  return (
    <button
      type="button"
      data-whats-new-button
      title={`What's new in Nuzky ${version}`}
      onClick={openWhatsNew}
      className="absolute top-1/2 right-1.5 h-6 -translate-y-1/2 rounded-md px-1.5 text-[12px] font-medium text-accent transition-colors duration-[120ms] ease-out hover:bg-white/[.08]"
    >
      What's new
    </button>
  );
}

/** For a gallery or plugin made for a newer Nuzky: the way to update while a newer version is out, as its menus offer it. */
export function UpdateNuzkyButton({ className = "" }: { className?: string }) {
  const { enabled, latest, canInstall, install, back } = useUpdates();
  if (!enabled || !latest) return null;
  if (back)
    return (
      <Button pill disabled disabledReason={`Nuzky ${back} is on its way.`} className={className}>
        Update to Nuzky {latest}
      </Button>
    );
  if (install?.stage === "downloading" || install?.stage === "installing")
    return (
      <Button pill disabled disabledReason="The update is on its way." className={className}>
        {install.stage === "downloading" ? `Downloading update…${install.percent !== null ? ` ${install.percent}%` : ""}` : "Installing update…"}
      </Button>
    );
  if (install)
    return (
      <Button variant="primary" pill className={className} onClick={() => void restartToUpdate()}>
        Restart to update
      </Button>
    );
  return (
    <Button variant="primary" pill className={className} onClick={() => void installUpdate()}>
      {canInstall ? `Update to Nuzky ${latest}` : `Download Nuzky ${latest}…`}
    </Button>
  );
}


/**
 * In the editor's top bar, only while a newer version is out or Nuzky goes back to an earlier one: an accent capsule, Update available, with the same menu;
 * while it downloads, the progress with Stop, as other downloads show it; then Restart to update,
 * or why it waits. Below 1280 px the project's name needs the room, so they lose words.
 */
export function UpdateButton() {
  const back = useUpdates((s) => s.back);
  const target = useUpdates((s) => (s.enabled ? (s.back ?? s.latest) : null));
  const version = useUpdates((s) => s.version);
  const install = useUpdates((s) => s.install);
  const blocked = useRestartBlocker();
  const compact = useWindowSize().w < 1280;
  const [menu, setMenu] = useState<{ at: { x: number; y: number }; keyboard: boolean; back: HTMLElement } | null>(null);
  if (!target) return null;
  const restart = back ? "Restart to go back" : "Restart to update";
  if (install?.stage === "downloading" || install?.stage === "installing")
    return (
      <span data-update-progress className={`bar flex h-[34px] shrink-0 items-center gap-1.5 rounded-full pr-1 text-[12px] font-medium text-fg ${compact ? "pl-2.5" : "pl-3"}`} role="status">
        <Loader2 size={14} className="shrink-0 animate-spin text-accent" />
        {install.stage === "downloading" ? (
          <>
            <span className={compact ? "sr-only" : ""}>Downloading {back ?? "update"}</span>
            {/* A fixed width, so the capsule keeps its size while the percentage grows. */}
            <span className="tabular w-[34px] shrink-0 text-right text-muted">{install.percent !== null && `${install.percent}%`}</span>
            <Button pill className="h-6 shrink-0 px-2.5 text-[12px]" title={back ? `Stop downloading Nuzky ${back}` : "Stop downloading the update"} onClick={cancelUpdate}>
              Stop
            </Button>
          </>
        ) : (
          <span className="pr-2">Installing {back ?? "update"}…</span>
        )}
      </span>
    );
  if (install && blocked)
    return (
      <span
        data-update-waiting
        role="status"
        title={`Nuzky ${target} is ready. ${waitFor(blocked)}.`}
        className={`bar flex h-[34px] shrink-0 items-center justify-center gap-1.5 rounded-full text-[12px] font-medium text-muted ${compact ? "w-[34px]" : "px-3.5"}`}
      >
        <RotateCw size={14} className="shrink-0" />
        <span className={compact ? "sr-only" : ""}>{waitFor(blocked)}</span>
      </span>
    );
  if (install)
    return compact ? (
      <div className="bar flex rounded-full">
        <IconButton round data-update-button label={`${restart} to Nuzky ${target}`} onClick={() => void restartToUpdate()} className="h-[34px] w-[34px]">
          <RotateCw size={16} className="text-accent" />
        </IconButton>
      </div>
    ) : (
      <Button variant="bar" pill data-update-button title={`${restart} to Nuzky ${target}`} onClick={() => void restartToUpdate()} className="h-[34px] text-[12px]">
        <RotateCw size={14} className="text-accent" /> {restart}
      </Button>
    );
  return (
    <>
      <Button
        variant="accent"
        pill
        data-update-button
        aria-haspopup="menu"
        aria-expanded={!!menu}
        aria-label={`Update available: Nuzky ${target}`}
        title={`Nuzky ${target} is available. You have ${version}.`}
        className={`h-[34px] shrink-0 text-[12px] ${compact ? "px-3" : ""}`}
        onClick={(e) => {
          const r = e.currentTarget.getBoundingClientRect();
          setMenu({ at: { x: r.left, y: r.bottom + 6 }, keyboard: e.detail === 0, back: e.currentTarget });
        }}
      >
        <CircleArrowDown size={14} className="text-accent" /> {compact ? "Update" : "Update available"}
      </Button>
      {menu && (
        <Menu
          items={updateMenu()}
          at={menu.at}
          label="Updates"
          keyboard={menu.keyboard}
          onClose={(chose) => {
            const back = menu.back;
            setMenu(null);
            if (!chose) back.focus();
            // After Update the button gives way to the progress, whose Stop takes the focus; otherwise it goes back to the button, not to the page.
            else
              requestAnimationFrame(() => {
                if (document.activeElement !== document.body) return;
                (back.isConnected ? back : document.querySelector<HTMLElement>("[data-update-progress] button"))?.focus();
              });
          }}
        />
      )}
    </>
  );
}
