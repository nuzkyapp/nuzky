"""The voice changer, the equalizer and the rooms of a talking head: each choice is heard on the clip's own sound before it
is chosen, without changing the project, and chosen it is in the export as in the preview's mix. A room rings on over the
next shot, and past the end of the video when the last frame is held. An agent sets the same over MCP."""
from e2e.harness import FIXTURES, Bridge, export, ffprobe, flow, press, unfold, wait

STORE = 'window.__nuzky.store.getState()'
CONTENT = f"""const c = {STORE}.snap.project.tracks[0].clips[arguments[0]]?.content;
    return c && {{voice: c.voiceEffect ?? null, room: c.room ?? null, equalizer: c.equalizer ?? null, speed: c.speed}}"""
INSPECTOR = "document.querySelector('aside[aria-label=Inspector]')"
SAID = f"return [...{INSPECTOR}.querySelectorAll('[role=status]')].map((e) => e.innerText).join(' | ')"


def listens(r, choice):
    r.s.run(f"{INSPECTOR}.querySelector(`[data-listen='${{arguments[0]}}']`).click()", choice)


def chooses(r, choice):
    r.s.run(f"{INSPECTOR}.querySelector(`[data-choice='${{arguments[0]}}']`).click()", choice)


@flow('sound-effects', 'Voice changer, equalizer and rooms: a choice plays on the clip before it is chosen and changes nothing, '
      'Stop puts the playhead back, a chosen one keeps the clip as long, a room rings on past the last frame, one Undo takes it '
      'back, and an agent sets them over MCP')
def sound_effects(r):
    r.import_media(FIXTURES / 'voice.mp4', FIXTURES / 'reel-1.mp4')
    for name in ('voice.mp4', 'reel-1.mp4'):
        r.add_clip(name)
    first, last = (c['id'] for c in r.track())
    r.focus_clip(first)
    r.s.run(f"[...{INSPECTOR}.querySelectorAll('[role=tab]')].find((t) => t.textContent === 'Audio').click()")
    opened = [unfold(r, title) for title in ('Voice changer', 'Equalizer', 'Echo and rooms')]
    r.check('the Audio tab has the three sections', all(opened), opened)
    r.seek(3_000_000)
    r.shot('sound-effects-none')

    transport = lambda: r.s.run(f'const s = {STORE}; return [s.playing, s.timeUs, s.snap.revision]')
    revision = transport()[2]
    r.s.run(f"{INSPECTOR}.querySelector('[data-listen=robot]').scrollIntoView({{block: 'center'}})")
    listens(r, 'robot')
    heard = wait(lambda: (t := transport())[0] and t[1] > 3_300_000 and t, 10)
    r.check('Listen plays the clip from the playhead', heard, transport())
    r.check('and says what plays', 'Playing Robot' in r.s.run(SAID), r.s.run(SAID))
    r.shot('sound-effects-listening')
    listens(r, 'megaphone')
    going = wait(lambda: 'Playing Megaphone' in r.s.run(SAID) and transport(), 5)
    r.check('another choice goes on from there', going and going[0] and going[1] > 3_300_000, going)
    listens(r, 'megaphone')
    stopped = wait(lambda: not (t := transport())[0] and t[1] == 3_000_000 and t, 5)
    r.check('Stop puts the playhead back', stopped, transport())
    r.check('and the project was never changed', transport()[2] == revision and r.s.run(CONTENT, 0)['voice'] is None, r.s.run(CONTENT, 0))

    length = r.track()[0]['durationUs']
    r.s.run(f"{INSPECTOR}.querySelector('[data-choice=higher]').focus()")
    press('Down')
    press('Return')
    chosen = wait(lambda: r.s.run(CONTENT, 0)['voice'], 5)
    r.check('the arrows and Enter choose the one below', chosen and chosen['kind'] == 'robot', chosen)
    chooses(r, 'clear')
    chooses(r, 'hall')
    both = wait(lambda: (c := r.s.run(CONTENT, 0))['room'] and c['equalizer'] and c, 5)
    r.check('the equalizer and the room join it', both and both['room']['kind'] == 'hall' and both['equalizer']['trebleDb'] == 5, both)
    r.check('the clip is as long as before', r.track()[0]['durationUs'] == length, r.track()[0])
    r.check('a room over the next shot is not cut off', 'cut off' not in r.s.run(SAID), r.s.run(SAID))
    r.shot('sound-effects-chosen')

    r.s.run(f'{STORE}.select([arguments[0], arguments[1]])', first, last)
    some = wait(lambda: (p := r.s.run(f"return {INSPECTOR}.querySelector('[data-choice=robot]')?.getAttribute('aria-pressed')")) == 'mixed' and p, 5)
    r.check('with both clips selected, a dash marks what one of them has', some)
    r.s.run(f"{INSPECTOR}.querySelector('[data-choice=robot]').scrollIntoView({{block: 'center'}})")
    r.shot('sound-effects-several')

    r.focus_clip(first)
    wait(lambda: r.s.run(f"return !!{INSPECTOR}.querySelector('[data-listen=radio]')"), 5)
    listens(r, 'radio')
    listens(r, 'radio')
    wait(lambda: False, 1.5)
    r.check('a double press of Listen leaves nothing playing', not transport()[0], transport())

    r.focus_clip(last)
    wait(lambda: r.s.run(f"return !!{INSPECTOR}.querySelector('[data-choice=hall]')"), 5)
    chooses(r, 'hall')
    said = wait(lambda: 'cut off' in (s := r.s.run(SAID)) and s, 5)
    r.check('a room past the last frame says so', said and '2.3 s' in said, r.s.run(SAID))
    r.s.run(f"{INSPECTOR}.querySelector('[data-choice=hall]').scrollIntoView({{block: 'center'}})")
    r.shot('sound-effects-cut-off')
    r.s.run(f"[...{INSPECTOR}.querySelectorAll('button')].find((b) => b.textContent.trim() === 'Hold last frame for 2.3 s').click()")
    held = wait(lambda: len(r.track()) == 3 and r.track(), 5)
    r.check('Hold last frame gives it room', held and held[2]['durationUs'] == 2_300_000, held)

    end = held[2]['startUs'] + held[2]['durationUs']
    probed, _ = ffprobe(export(r, 'effects.mp4'))
    r.check('the export is as long as the timeline', abs(probed - end / 1e6) < 0.1, [probed, end])
    r.s.call(f'{STORE}.undo()')
    r.check('one Undo takes the held frame back', wait(lambda: len(r.track()) == 2, 5), r.track())

    bridge = Bridge(r, r.saved_project())
    run = bridge.call('begin_run', {'label': 'A phone call'})['run_id']
    bridge.call('apply_edits', {'run_id': run, 'request_id': 'phone', 'edits': [
        {'type': 'updateClip', 'clipId': first, 'voiceEffect': {'kind': 'telephone'}, 'room': {'kind': 'none'}, 'equalizer': {}}]})
    ended = bridge.call('end_run', {'run_id': run, 'action': 'keep'})
    bridge.close()
    now = wait(lambda: (c := r.s.run(CONTENT, 0))['voice']['kind'] == 'telephone' and c, 5)
    r.check('an agent makes it a phone call', now and now['room'] is None and now['equalizer'] is None, [now, ended])
    r.check('no error toast', not r.errors(), r.errors())
