"""Pauses sped up instead of cut: in the Transcript tab 4x makes Remove pauses speed every pause up, the video and its
sound play faster there as the timeline and the text show, the export keeps the pause's room tone at its pitch with no
click at its edges, and one Undo takes it back. Remove retakes and pauses then cuts the retakes and speeds the pauses
up, and an agent does the same over MCP with speed_up_pauses."""
import json
import subprocess
import time

import numpy as np

from e2e.harness import CLI, FIXTURES, MODELS, Bridge, flow, link_models, wait, webdriver

TAKE = FIXTURES / 'reel-1.mp4'
MODEL = 'large-v3-turbo-q5_0'
LIST = '[role=listbox][aria-label=Transcript]'
CHIPS = f"""return [...document.querySelectorAll('{LIST} [role=option][aria-label]')]
    .map((e) => e.getAttribute('aria-label')).filter((l) => /^Pause/.test(l));"""
BUTTON = """return [...document.querySelectorAll('button')].map((b) => b.textContent.trim())
    .find((t) => /^(Speed up|Remove) (\\d+ pauses?|pauses)/.test(t)) ?? null;"""
MAIN = """return window.__nuzky.store.getState().snap.project.tracks[0].clips
    .map((c) => ({start: c.startUs, end: c.startUs + c.durationUs, speed: c.content.speed, keepPitch: !!c.content.keepPitch}));"""
OPEN = """const d = document.querySelector('[role=dialog][aria-label="How tight cuts are"]'); if (d) return true;
const b = document.querySelector('[data-cut-settings]'); if (!b) return false; b.click(); return true;"""
TOASTS = "return window.__nuzky.store.getState().toasts.map((t) => t.text)"
RATE = 48000


def setup(r):
    missing = [str(p) for p in (TAKE, MODELS / f'ggml-{MODEL}.bin') if not p.exists()]
    if missing:
        raise RuntimeError(f'run scripts/fixtures.sh first, missing: {missing}')
    link_models(r, ('ggml-silero-v5.1.2.bin', f'ggml-{MODEL}.bin'))


def click(r, js):
    return r.s.run(f"const e = {js}; if (!e) return false; e.click(); return true;")


def sound(path):
    raw = subprocess.run(['ffmpeg', '-v', 'error', '-i', str(path), '-ac', '1', '-ar', str(RATE), '-f', 'f32le', '-'],
                         capture_output=True, check=True).stdout
    return np.frombuffer(raw, dtype=np.float32)


def centroid(samples):
    spectrum = np.abs(np.fft.rfft(samples * np.hanning(len(samples))))
    return float((spectrum * np.fft.rfftfreq(len(samples), 1 / RATE)).sum() / spectrum.sum())


def edges(r, sped, out):
    """The export keeps room tone at its pitch in a sped pause and clicks at none of its edges."""
    subprocess.run([str(CLI), 'render', str(r.saved_project()), str(out)], env=r.launch_env(), check=True,
                   capture_output=True, timeout=600)
    heard, source = sound(out), sound(TAKE)
    length = max(c['end'] for c in sped['main'])
    r.check('the export is as long as the timeline', abs(len(heard) / RATE - length / 1e6) < 0.1, [len(heard) / RATE, length / 1e6])
    jumps, ratios = [], []
    for clip in (c for c in sped['main'] if c['speed'] > 1):
        a, b = (int(t * RATE / 1e6) for t in (clip['start'], clip['end']))
        rest = np.abs(np.diff(heard[a + 480:b - 480])) if b - a > 1500 else np.abs(np.diff(heard[a:b]))
        for edge in (a, b):
            around = np.abs(np.diff(heard[edge - 240:edge + 240]))
            jumps.append(float(around.max() / (np.percentile(rest, 99) + 1e-9)))
        # The same room tone in the take at 1x, from where the sped piece starts in the file.
        pause = heard[a:b]
        at = int(clip['source'] * RATE / 1e6)
        ratios.append(centroid(pause) / centroid(source[at:at + len(pause)]))
    r.check('no edge of a sped pause clicks: no jump there is twice the loudest of the pause itself', max(jumps) < 2, jumps)
    r.check('the room tone keeps its pitch, not 4x higher', all(0.6 < x < 1.6 for x in ratios), ratios)


@flow('pause-speed', 'Pauses sped up instead of cut: the timeline and the text show them, the export keeps their sound '
      'at its pitch without clicks, one Undo takes them back, and an agent speeds them up over MCP', before=setup,
      reuse_transcripts=True)
def pause_speed(r):
    r.import_media(TAKE)
    r.add_clip('reel-1.mp4')
    r.s.run("window.__nuzky.speech.setState({model: arguments[0], language: 'cs'})", MODEL)
    r.s.run("document.querySelector('[data-tab=transcript]').click()")
    if not r.check('the Transcript tab offers to transcribe', wait(lambda: r.s.run("return !!document.querySelector('[data-transcribe]')"), 10)):
        return
    r.s.run("document.querySelector('[data-transcribe]').click()")
    if not r.check('the transcript shows the words and pauses', wait(lambda: len(r.s.run(CHIPS, retries=3) or []) >= 3, 600, 1)):
        return
    before = r.s.run(MAIN)
    pauses = len(r.s.run(CHIPS))
    r.shot('before')

    r.s.run(OPEN)
    click(r, "document.querySelector('[role=group][aria-label=Pauses] [data-seg=\"4\"]')")
    r.check('4x makes the button speed the pauses up', wait(lambda: (r.s.run(BUTTON) or '').startswith(f'Speed up {pauses} pauses 4x'), 10),
            r.s.run(BUTTON))
    time.sleep(1)
    r.shot('speed-chosen')
    for width, height in ((1024, 640), (1440, 900)):
        webdriver('POST', r.s.path + '/window/rect', {'width': width, 'height': height})
        wait(lambda: r.s.run('return window.innerWidth') == width, 5)
        if width == 1024:
            time.sleep(0.5)
            r.shot('speed-chosen-1024')
            inside = r.s.run("""const pane = document.querySelector('[role=group][aria-label=Pauses]').closest('.border-b').getBoundingClientRect();
                const parts = [document.querySelector('[role=group][aria-label=Pauses]'),
                    [...document.querySelectorAll('button')].find((b) => b.textContent.trim().startsWith('Speed up '))];
                return parts.every((e) => { const b = e.getBoundingClientRect(); return b.left >= pane.left && b.right <= pane.right; });""")
            r.check('in the smallest window Cut, the speeds and Speed up fit the panel', inside)
    click(r, "[...document.querySelectorAll('button')].find((b) => b.textContent.trim().startsWith('Speed up '))")
    if not r.check('every pause plays 4x, keeping its pitch, and the words around stay at 1x',
                   wait(lambda: sum(c['speed'] == 4 for c in r.s.run(MAIN)) == pauses, 10)
                   and all(c['keepPitch'] for c in r.s.run(MAIN) if c['speed'] == 4), r.s.run(MAIN)):
        return
    main = r.s.run(MAIN)
    r.check('the video got shorter', main[-1]['end'] < before[-1]['end'], [before[-1]['end'], main[-1]['end']])
    chips = r.s.run(CHIPS)
    r.check('the text shows each pause sped up in place of its chip',
            len(chips) == pauses and all(c.startswith('Pause sped up 4x') for c in chips), chips)
    r.check('a toast says what sped up, with Undo', any(t.startswith(f'Sped up {pauses} pauses 4x') for t in r.s.run(TOASTS)), r.s.run(TOASTS))
    marks = r.s.run("""const sped = window.__nuzky.store.getState().snap.project.tracks[0].clips.filter((c) => c.content.speed === 4);
        return sped.map((c) => { const e = document.querySelector(`[data-clip-id='${c.id}']`);
            return {width: Math.round(e.getBoundingClientRect().width), marked: e.textContent.includes('4x') || !!e.querySelector('[aria-label="Plays at 4x"]')}; });""")
    r.check('the timeline marks every sped piece wide enough with its speed or the gauge',
            len(marks) == pauses and all(m['marked'] for m in marks if m['width'] > 14), marks)
    r.seek(next(c for c in main if c['speed'] == 4)['start'] + 20_000)
    time.sleep(1)
    r.shot('sped')

    # Where each sped piece starts in the file, for the room tone at 1x.
    saved = lambda: json.loads(r.saved_project().read_text())
    wait(lambda: sum(c['content'].get('speed', 1) == 4 for c in saved()['tracks'][0]['clips']) == pauses, 10)
    for clip, stored in zip(main, saved()['tracks'][0]['clips']):
        clip['source'] = stored['content']['sourceInUs']
    edges(r, {'main': main}, r.work / 'sped.mp4')

    r.s.run("window.__nuzky.store.getState().undo()")
    r.check('one Undo plays the pauses at 1x again', wait(lambda: r.s.run(MAIN) == before, 10), r.s.run(MAIN))
    r.check('and the text shows the pauses again', wait(lambda: all(c.startswith('Pause,') for c in r.s.run(CHIPS)), 5), r.s.run(CHIPS))

    click(r, "document.querySelector('[data-remove-retakes]')")
    r.check('Remove retakes, speed up pauses cuts the retakes and speeds up the pauses left',
            wait(lambda: any(c['speed'] == 4 for c in r.s.run(MAIN)) and r.s.run(
                f"return document.querySelectorAll('{LIST} [aria-label^=\"Cut \"]').length") > 0, 10), r.s.run(MAIN))
    r.shot('rough-cut')
    r.s.run("window.__nuzky.store.getState().undo()")
    if not r.check('and one Undo takes back both', wait(lambda: r.s.run(MAIN) == before, 10), r.s.run(MAIN)):
        return

    bridge = Bridge(r, r.saved_project())
    try:
        run = bridge.call('begin_run', {'label': 'Speed up pauses'})['run_id']
        transcript = bridge.call('get_transcript', {})
        done = bridge.call('edit_transcript', {'run_id': run, 'request_id': 'sped', 'transcript_key': transcript['transcript_key'],
                                               'shorten_pauses_us': 500_000, 'speed_up_pauses': 3})
        r.check('edit_transcript with speed_up_pauses speeds the pauses up and cuts nothing',
                done['sped_up']['speed'] == 3 and done['ranges'] == [] and done['removed_us'] > 0, done)
        again = bridge.call('get_transcript', {})
        r.check('get_transcript marks those pauses sped up', any(p.get('sped_up') == 3 for p in again['pauses']), again['pauses'])
        bridge.call('end_run', {'run_id': run, 'action': 'keep'})
    finally:
        bridge.close()
    r.check("the app's text shows the agent's pauses sped up 3x",
            wait(lambda: any(c.startswith('Pause sped up 3x') for c in r.s.run(CHIPS) or []), 10), r.s.run(CHIPS))
    wait(lambda: not r.state()['aiRun'], 10)
    time.sleep(6)
    r.shot('agent')
