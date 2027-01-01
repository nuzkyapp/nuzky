"""The intro: a person's own video is cut one drawn move at a time, by hand and with an AI, until the whole editor is there."""
import subprocess, time
from pathlib import Path

from e2e.harness import FIXTURES, flow, link_models, press, wait
from e2e.setup import relaunch

FAKE = Path(__file__).resolve().parent / 'fake_agent'
SAID = [(0, 1.8), (1.8, 4.9), (4.9, 12.9), (0, 1.8)]
PAUSES = [2.4, 1.8, 2.1]
WHOLE = sum(b - a for a, b in SAID) + sum(PAUSES)

STATE = """const n = window.__nuzky, s = n.store.getState(), i = n.intro.getState(), p = s.snap.project;
const clips = (kind) => p.tracks.filter((t) => t.kind === kind).flatMap((t) => t.clips);
return {step: document.querySelector('[data-intro-move]')?.dataset.introMove ?? null, state: i.state, start: !!document.querySelector('[data-intro-start]'),
  drawn: document.querySelectorAll('[data-pause]').length, clips: p.tracks.find((t) => t.id === 'main').clips.length,
  seconds: Math.max(0, ...p.tracks.find((t) => t.id === 'main').clips.map((c) => c.startUs + c.durationUs)) / 1e6,
  captions: p.tracks.filter((t) => t.id !== 'main').reduce((sum, t) => sum + t.clips.length, 0), song: !!document.querySelector('[data-song-lane]'),
  words: i.words.state, draws: n.nextMove.getState().on, text: document.body.innerText};"""

MENU = "return !!document.querySelector('[role=listbox][aria-label=\"You speak\"]')"


def talk(r):
    """A talk with three long pauses, as long as `PAUSES` says."""
    path = r.work / 'My talk.mp4'
    parts, joined = [], ''
    for i, (start, end) in enumerate(SAID):
        parts.append(f'[0:a]atrim={start}:{end},asetpts=PTS-STARTPTS,aresample=48000,aformat=channel_layouts=mono[s{i}]')
        joined += f'[s{i}]'
        if i < len(PAUSES):
            parts.append(f'anullsrc=r=48000:cl=mono,atrim=0:{PAUSES[i]}[p{i}]')
            joined += f'[p{i}]'
    parts.append(f'{joined}concat=n={len(SAID) + len(PAUSES)}:v=0:a=1[a]')
    subprocess.run(['ffmpeg', '-v', 'error', '-i', str(FIXTURES / 'talk.mp4'), '-f', 'lavfi', '-i', f'testsrc2=s=1280x720:r=30:d={WHOLE}',
                    '-filter_complex', ';'.join(parts), '-map', '1:v', '-map', '[a]', '-pix_fmt', 'yuv420p', '-shortest', str(path)], check=True)
    return path


def state(r):
    return r.s.run(STATE)


def at(r, step, timeout=20):
    return wait(lambda: state(r)['step'] == step, timeout)


def click(r, text):
    return r.s.run("""const b = [...document.querySelectorAll('button')].find((b) => b.innerText.trim().startsWith(arguments[0]) || b.ariaLabel === arguments[0]);
        b?.click(); return !!b;""", text)


def first_cuts(r, video):
    """From the first step to the first pause cut out with the person's own keys."""
    r.s.run('window.__nuzky.startIntro()')
    r.check('it starts by asking for a video', wait(lambda: state(r)['start'], 5), state(r)['text'][:300])
    r.s.run('window.__nuzky.openIntroVideos([arguments[0]])', str(video))
    r.check('the language menu opens', at(r, 'listen') and r.s.run("document.querySelector('#intro-language')?.click(); return true") and wait(lambda: r.s.run(MENU), 2))
    time.sleep(3)
    r.check('the step waits while it is open', r.s.run(MENU) and state(r)['step'] == 'listen', state(r))
    r.key('Escape')
    r.check('Esc closes only the menu, and then the pauses are drawn and the first cut is next', at(r, 'split') and state(r)['drawn'] == len(PAUSES), state(r))
    r.check('nothing drawn is in the project', state(r)['clips'] == 1 and abs(state(r)['seconds'] - WHOLE) < 0.1, state(r))
    press('s')
    r.check('S splits where the pause begins', at(r, 'trim', 5) and state(r)['clips'] == 2, state(r))
    press('q')
    r.check('Q takes the pause out', wait(lambda: state(r)['step'] in ('rest', 'ask'), 5) and state(r)['seconds'] < WHOLE - PAUSES[0] + 0.5, state(r))


def finish(r):
    r.check('the words wait as captions', at(r, 'captions', 300), state(r))
    r.check('and are not in the project yet', state(r)['captions'] == 0)
    r.shot('captions')
    r.check('a click on a style makes them', click(r, 'Yellow captions') and wait(lambda: state(r)['state'] == 'done', 60) and state(r)['captions'] > 0, state(r))
    r.check('the whole editor is there with the next move drawn', wait(lambda: state(r)['song'], 5) and state(r)['draws']
            and all(t in state(r)['text'] for t in ('Your first edit is done', 'Export', 'Draw the next move')), state(r))
    r.shot('whole-editor')


@flow('intro', 'A first video cut by hand: the drawn pauses go with the person\'s own keys, one is kept, Skip and a restart in the middle '
      'lose nothing, the captions are made in a style and the whole editor shows', before=link_models, home=True, reuse_transcripts=True)
def intro(r):
    first_cuts(r, talk(r))
    r.shot('the-rest')
    r.key('Escape')
    r.check('Esc shows the whole editor with the cut in it', wait(lambda: state(r)['state'] == 'skipped', 3) and state(r)['clips'] == 2 and 'Export' in state(r)['text'], state(r))
    r.check('Back to intro goes on at the same step', click(r, 'Back to intro') and at(r, 'rest', 5), state(r))
    r.s.run('window.__nuzky.newProjectFromMedia([arguments[0]])', str(FIXTURES / 'portrait.mp4'))
    r.check('another project opens without the intro', wait(lambda: state(r)['step'] is None and state(r)['clips'] == 1, 10), state(r))
    r.wait_saved()
    relaunch(r)
    r.check('the next launch goes back to the intro, though the other project was used last', at(r, 'rest') and state(r)['clips'] == 2, state(r))
    kept = state(r)['seconds']
    r.s.run("document.querySelectorAll('[data-pause-button]')[0].click()")
    r.check('a click keeps a pause', wait(lambda: 'Cut the other one' in state(r)['text'], 3), state(r)['text'][:600])
    r.s.run('document.activeElement.blur()')
    press('Return')
    r.check('Enter cuts only the other', wait(lambda: kept - PAUSES[2] - 0.1 < state(r)['seconds'] < kept - PAUSES[2] + 0.5, 5), [kept, state(r)])
    r.key('z', ctrlKey=True)
    r.check('one Undo brings it back and the step with it', at(r, 'rest', 5) and abs(state(r)['seconds'] - kept) < 0.05, state(r))
    r.key('z', ctrlKey=True, shiftKey=True)
    finish(r)
    r.check('nothing went wrong', r.errors() == [], r.errors())


def with_agent(r):
    link_models(r)
    r.env.update(NUZKY_AGENT_CLAUDE=str(FAKE), NUZKY_FAKE_AGENT_LOG=str(r.work / 'fake'))


@flow('intro-ai', 'The same first video with an AI connected: Enter sends the request that is written, the agent cuts exactly the drawn '
      'pauses, and one Undo takes them all back', before=with_agent, home=True, reuse_transcripts=True)
def intro_ai(r):
    first_cuts(r, talk(r))
    r.check('the request waits in the AI panel', at(r, 'ask', 10) and wait(lambda: r.s.run('return window.__nuzky.agent.getState().draft') == 'Cut the other two pauses', 5),
            r.s.run('return window.__nuzky.agent.getState().draft'))
    r.shot('ask')
    before = state(r)['seconds']
    press('Return')
    r.check('it says the AI is cutting', at(r, 'working', 10), state(r))
    r.check('the AI cuts the pauses and nothing else', wait(lambda: state(r)['drawn'] == 0, 30) and abs(before - state(r)['seconds'] - PAUSES[1] - PAUSES[2]) < 0.9, [before, state(r)])
    r.check('then the captions are next', at(r, 'captions', 300), state(r))
    r.key('z', ctrlKey=True)
    r.check('one Undo takes all of it back', wait(lambda: abs((now := state(r))['seconds'] - before) < 0.05 and now['drawn'] == 2, 5), [before, state(r)])
    r.key('z', ctrlKey=True, shiftKey=True)
    finish(r)
    r.check('nothing went wrong', r.errors() == [], r.errors())
