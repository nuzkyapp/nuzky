import { useFocusEffect, useRouter } from 'expo-router';
import { CircleAlert } from 'lucide-react-native';
import { useCallback, useEffect, useState } from 'react';

import { Notice } from './components/Notice';
import { message, result, useEngine } from './engine';
import { resumeIntro } from './intro';
import { say } from './Messages';
import { startTelemetry, useTelemetry } from './telemetry';
import { startWelcome, useWelcome } from './welcome/steps';
import { startWhatsNew, useFresh } from './whatsNew';

/** Once the engine runs: what this start has to say or ask on Home. */
export async function greet() {
  await startWelcome();
  startWhatsNew(useEngine.getState().version);
  await startTelemetry();
}

let told = false;

/** Leaves the question and the news to the next start: the welcome was on screen in this one. */
export function greetLater() {
  told = true;
  useTelemetry.setState({ due: false });
}

/** On Home, one at a time: after a crash its notice, then the question what Nuzky may send its author, then that it was
 * updated. */
export function useGreeting() {
  const router = useRouter();
  const crashed = useEngine((s) => s.crashed);
  const due = useTelemetry((s) => s.due);
  const asked = useTelemetry((s) => s.status !== null);
  useFocusEffect(
    useCallback(() => {
      if (crashed || !asked || useWelcome.getState().due) return;
      if (resumeIntro(router)) return;
      if (due) {
        useTelemetry.setState({ due: false });
        return router.push('/improve');
      }
      const { version, fresh } = useFresh.getState();
      if (told || fresh.length === 0) return;
      told = true;
      say(`Updated to Nuzky ${version}.`, { label: "What's new", run: () => router.push('/whats-new') });
    }, [crashed, due, asked, router]),
  );
}

let sent = false;

/** After Nuzky closed unexpectedly: its report goes to Nuzky's author when the user says so, or by itself when they share
 * problems. */
export function CrashNotice({ bottom }: { bottom: number }) {
  const router = useRouter();
  const crashed = useEngine((s) => s.crashed);
  const status = useTelemetry((s) => s.status);
  const [failed, setFailed] = useState(false);
  const shares = !!status?.problems && !failed;
  useEffect(() => {
    if (!crashed || !shares || sent) return;
    sent = true;
    result('sendCrashReport').catch(() => setFailed(true));
  }, [crashed, shares]);
  if (!crashed || !status) return null;

  const close = () => useEngine.setState({ crashed: false });
  const report = () => {
    close();
    router.push('/report');
  };
  const send = async () => {
    close();
    try {
      await result('sendCrashReport');
      say('Crash report sent. Thank you!');
    } catch (e) {
      say(message(e), { label: 'Report a problem', run: () => router.push('/report') });
    }
  };
  return (
    <Notice
      Icon={CircleAlert}
      title="Nuzky closed unexpectedly"
      text={`Your projects are as they were last saved. ${
        shares
          ? 'Nuzky sends its author a report of it.'
          : failed
            ? 'The report of it could not be sent.'
            : "The report tells Nuzky's author about your phone, what you did last and the end of the log, without your name, videos or text."
      }`}
      action={shares ? 'Report a problem' : 'Send crash report'}
      onAction={shares ? report : send}
      more={shares ? undefined : { label: 'Report a problem', onPress: report }}
      onClose={close}
      bottom={bottom}
    />
  );
}
