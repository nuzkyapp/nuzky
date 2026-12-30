import { Check, Loader2 } from "lucide-react";
import { PRESETS, useKeys } from "../../lib/keys";
import { askKeysQuestion } from "../../lib/keysQuestion";
import { backToIntro, startIntro, useIntro } from "../../lib/intro";
import { closeSettings } from "../../lib/settings";
import { SETUP_STEPS, useSetup } from "../../lib/setup";
import { useEditor } from "../../lib/store";
import { byHand, checkForUpdates, chooseEarlier, downloadUpdate, earlierVersions, setAutoCheck, useUpdates } from "../../lib/updates";
import { welcomeAgain } from "../../lib/welcome";
import { hasNotes, openWhatsNew } from "../../lib/whatsNew";
import { Button, Switch } from "../ui";
import { UpdateNuzkyButton } from "../Updates";
import { Group, Item } from "./parts";
import { TerminalSection } from "./TerminalSection";

/** Settings › General: which Nuzky this is and its updates, and the ways to get started again. */
export function GeneralPane() {
  const { version, enabled, way, auto, latest, checking, install, back } = useUpdates();
  const done = useSetup((s) => SETUP_STEPS.filter((step) => s.states[step] === "done").length);
  const busy = checking ? "Checking for updates…" : install ? `${back ? `Nuzky ${back}` : "The update"} is on its way.` : undefined;
  const earlier = earlierVersions().length > 0 && !install;
  const path = useEditor((s) => s.snap?.path);
  const skipped = useIntro((s) => s.state === "skipped" && s.project !== null && s.project === path);
  const preset = useKeys((s) => PRESETS[s.preset].name);

  return (
    <div className="flex flex-col gap-4">
      <Group title="Updates" id="updates">
        <Item
          title={`Nuzky ${version}`}
          detail={
            way === "flathub" ? (
              "Flathub updates this copy, in your software app or with flatpak update."
            ) : !enabled ? (
              "This copy doesn't update itself."
            ) : checking === "manual" ? (
              <span className="flex items-center gap-1">
                <Loader2 size={12} className="shrink-0 animate-spin" /> Checking for updates…
              </span>
            ) : latest ? (
              [`Nuzky ${latest} is available.`, byHand()].filter(Boolean).join(" ")
            ) : (
              <span className="flex items-center gap-1">
                <Check size={12} strokeWidth={3} className="shrink-0 text-ok" /> Up to date
              </span>
            )
          }
        >
          {enabled && latest ? (
            <UpdateNuzkyButton />
          ) : (
            enabled && (
              <Button pill disabled={!!busy} disabledReason={busy} onClick={() => void checkForUpdates(true)}>
                Check now
              </Button>
            )
          )}
        </Item>
        {enabled && (
          <Item id="auto-update" title="Check automatically" detail="Once a day. Nuzky reads only the newest version number.">
            <Switch label="Check for updates automatically" checked={auto} onChange={setAutoCheck} />
          </Item>
        )}
        {(hasNotes(version) || (enabled && latest) || earlier) && (
          <div className="flex flex-wrap gap-x-4 gap-y-1 border-t border-white/[.05] px-3.5 py-2">
            {hasNotes(version) && (
              <button
                type="button"
                onClick={() => {
                  closeSettings();
                  openWhatsNew();
                }}
                className="text-[12px] font-medium text-accent hover:underline"
              >
                What's new in this version…
              </button>
            )}
            {enabled && latest && (
              <button type="button" onClick={downloadUpdate} className="text-[12px] font-medium text-accent hover:underline">
                What's new in Nuzky {latest}…
              </button>
            )}
            {earlier && (
              <button
                type="button"
                onClick={() => {
                  closeSettings();
                  void chooseEarlier();
                }}
                className="text-[12px] font-medium text-accent hover:underline"
              >
                Go back to an earlier version…
              </button>
            )}
          </div>
        )}
      </Group>
      <Group title="Getting started">
        <Item id="setup" title="Get set up" detail={`${done} of ${SETUP_STEPS.length} done`}>
          <Button
            pill
            onClick={() => {
              closeSettings();
              useSetup.getState().openSetup();
            }}
          >
            Open
          </Button>
        </Item>
        <Item id="welcome" title="Setup" detail="Your keys, AI, account and what Nuzky may send, in five cuts">
          <Button
            pill
            onClick={() => {
              closeSettings();
              welcomeAgain();
            }}
          >
            Run again
          </Button>
        </Item>
        <Item id="intro" title="Play the intro again" detail={skipped ? "You skipped it in the open project" : "On a new project with a video of yours"}>
          <div className="flex gap-2">
            {skipped && (
              <Button
                pill
                onClick={() => {
                  closeSettings();
                  backToIntro();
                }}
              >
                Go on
              </Button>
            )}
            <Button
              pill
              onClick={() => {
                closeSettings();
                void startIntro();
              }}
            >
              Start
            </Button>
          </div>
        </Item>
        <Item id="keys-question" title="Keys from another editor" detail={`Keys like ${preset}`}>
          <Button
            pill
            onClick={() => {
              closeSettings();
              askKeysQuestion();
            }}
          >
            Ask again
          </Button>
        </Item>
      </Group>
      <TerminalSection />
    </div>
  );
}
