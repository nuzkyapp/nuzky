import subprocess, time

from e2e.harness import CLI, FIXTURES, Bridge, flow, unfold, wait
from e2e.screens import EDITOR, FAKE, SIZES, close_all, resize, set_ai, step

ST = 'window.__nuzky.store.getState()'
TAB = """const t = document.querySelector(`[role=tablist][aria-label="Clip settings"] [data-tab="${arguments[0]}"]`);
if (!t) return false; t.click(); return true"""
TABS = "return [...document.querySelectorAll('[role=tablist][aria-label=\"Clip settings\"] [role=tab]')].map((t) => t.textContent.trim())"
HEADER = "const h = document.querySelector('aside[aria-label=Inspector] > div:first-child'); return h ? h.innerText.split('\\n') : null"
DETAIL = "return document.querySelector('aside[aria-label=Inspector] > div:first-child [title] + [title]')?.title ?? null"
PROJECT = """const a = document.querySelector('aside[aria-label=Inspector]');
return a && {ratio: a.querySelector('[role=group][aria-label="Aspect ratio"] [aria-pressed=true]')?.textContent ?? null,
  fps: a.querySelector('[role=group][aria-label="Frame rate"] [aria-pressed=true]')?.textContent ?? null,
  status: !!a.querySelector('ul[aria-label="Project status"]'), music: !!a.querySelector('button[aria-label="Add music"], button[aria-label="Edit music"]')}"""
CANVAS = f'return (({{width, height, fps}}) => ({{width, height, fps}}))({ST}.snap.project.canvas)'


def setup(r):
    project = r.work / 'data/nuzky/projects/inspector.nuzky'
    subprocess.run([str(CLI), 'new', str(project), str(FIXTURES / 'talk.mp4'), str(FIXTURES / 'wide.mp4')], env=r.env, check=True, capture_output=True)
    r.env.update(NUZKY_AGENT_CLAUDE=str(FAKE), NUZKY_AGENT_CODEX=str(r.work / 'no-codex'), NUZKY_FAKE_AGENT_LOG=str(r.work / 'fake'))


def select(r, clip_id, tab=None):
    r.s.run(f'{ST}.select(arguments[0] ? [arguments[0]] : [])', clip_id)
    if tab:
        wait(lambda: r.s.run(TAB, tab), 5)
    time.sleep(0.8)


def show(r, title):
    r.s.run("""const h = [...document.querySelectorAll('aside[aria-label=Inspector] h3')].find((h) => h.textContent === arguments[0]);
               h?.scrollIntoView({block: 'start'})""", title)
    time.sleep(0.5)


@flow('screens-inspector', 'The inspector at 1440 x 900, 1512 x 945 and 1024 x 640: the project with nothing on the timeline, with music, '
      'a video clip in each tab with Animation folded in Video, a title, an image, an adjustment layer, a freeze frame and a '
      'backwards clip, and the clip and the project while an agent edits', before=setup)
def screens_inspector(r):
    wait(lambda: r.s.run(EDITOR), 20)
    set_ai(r, False)
    main = r.track()
    r.s.run(f"{ST}.edit({{type: 'deleteClips', clipIds: arguments[0]}})", [c['id'] for c in main])
    wait(lambda: not r.track(), 5)
    for width, height in SIZES:
        resize(r, width, height)
        close_all(r)
        select(r, None)
        step(r, f'{width}x{height}-project-empty', lambda: time.sleep(0.5))
    project = r.s.run(PROJECT)
    r.check('nothing selected shows Aspect ratio and Frame rate with the project\'s values, Music, and no Project status',
            project and project['ratio'] and project['fps'] and project['music'] and not project['status'], project)
    before = r.s.run(CANVAS)
    other = next(f for f in ('16:9', '9:16') if f != project['ratio'])
    r.s.run("[...document.querySelectorAll('[role=group][aria-label=\"Aspect ratio\"] button')].find((b) => b.textContent === arguments[0]).click()", other)
    r.s.run("[...document.querySelectorAll('[role=group][aria-label=\"Frame rate\"] button')].find((b) => b.textContent === '25').click()")
    after = wait(lambda: (lambda c: c if c['fps'] == 25 and c['width'] == before['height'] else None)(r.s.run(CANVAS)), 5) or r.s.run(CANVAS)
    r.check('a quick Aspect ratio then Frame rate change keeps both', after['fps'] == 25 and (after['width'], after['height']) == (before['height'], before['width']), [before, after])
    r.s.run(f'{ST}.undo()')
    time.sleep(0.5)
    r.s.run(f'{ST}.undo()')
    r.check('two undos take both back', wait(lambda: r.s.run(CANVAS) == before, 5), r.s.run(CANVAS))

    r.add_clip('talk.mp4')
    r.add_clip('wide.mp4')
    r.import_media(FIXTURES / 'music.mp3', FIXTURES / 'face-open.png')
    r.s.call(f"""(() => {{ const st = {ST}; const a = st.snap.project.assets.find((a) => a.name === 'music.mp3');
        return st.edit({{type: 'addClip', assetId: a.id, startUs: 0, trackId: null}}); }})()""")
    r.s.run(f"{ST}.edit({{type: 'addText', startUs: 1000000, text: 'AIRTIME\\nover the ridge', style: {{fontSize: 120, color: '#ffffff'}}}})")
    r.s.call(f"""(() => {{ const st = {ST}; const a = st.snap.project.assets.find((a) => a.name === 'face-open.png');
        return st.edit({{type: 'addPictureInPicture', assetId: a.id, startUs: 0, durationUs: null}}); }})()""")
    r.s.run(f"{ST}.edit({{type: 'addAdjustment', startUs: 6000000, durationUs: 2000000, adjust: null}})")
    time.sleep(1)
    talk, wide = r.track()[:2]
    r.s.run(f"{ST}.edit({{type: 'setAnimation', clipId: arguments[0], slot: 'in', animation: {{kind: 'fade', durationUs: 500000}}}})", talk['id'])
    r.s.run(f"{ST}.edit({{type: 'updateClip', clipId: arguments[0], reverse: true}})", wide['id'])
    r.s.run(f"{ST}.edit({{type: 'freezeFrame', clipId: arguments[0], atUs: 1500000}})", talk['id'])
    wait(lambda: len(r.track()) == 4, 5)
    clips = r.track()
    talk, still, backwards = clips[0], clips[1], clips[3]
    project = r.s.run(f'return {ST}.snap.project')
    every = [c for t in project['tracks'] for c in t['clips']]
    text = next(c['id'] for c in every if c['content']['type'] == 'text')
    adjustment = next(c['id'] for c in every if c['content']['type'] == 'adjustment')
    image_asset = next(a['id'] for a in project['assets'] if a['name'] == 'face-open.png')
    image = next(c['id'] for c in every if c['content'].get('assetId') == image_asset)

    select(r, talk['id'], 'video')
    r.check('a video with sound has Video, Audio, Speed and Color', r.s.run(TABS) == ['Video', 'Audio', 'Speed', 'Color'], r.s.run(TABS))
    header = r.s.run(HEADER)
    r.check('its header says the kind, the length, the resolution and the frame rate, and its tooltip where it starts',
            header and header[1].startswith('Video · 00:0') and header[1].endswith(' fps') and ' fps · from 00:00.00 of ' in (r.s.run(DETAIL) or ''),
            [header, r.s.run(DETAIL)])
    r.check('Animation is a fold of the Video tab that says what is set', unfold(r, 'Animation'))
    r.s.run("const b = [...document.querySelectorAll('aside[aria-label=Inspector] section button[aria-expanded]')].find((b) => b.querySelector('h3')?.textContent === 'Animation'); b.click()")
    folded = r.s.run("return [...document.querySelectorAll('aside[aria-label=Inspector] section button[aria-expanded]')].find((b) => b.querySelector('h3')?.textContent === 'Animation')?.innerText.replace(/\\s+/g, ' ')")
    r.check('folded, Animation says In: Fade 0.5 s', folded == 'Animation In: Fade 0.5 s', folded)
    select(r, text, 'text')
    header = r.s.run(HEADER)
    r.check("a title's header is its first line and says Title", header and header[0] == 'AIRTIME' and header[1].startswith('Title · 00:0'), header)
    r.check('the Text tab has no Text title over its field',
            not r.s.run("return [...document.querySelectorAll('aside[aria-label=Inspector] h3')].some((h) => h.textContent === 'Text')"))
    select(r, image, 'video')
    r.check('an image has Image and Color', r.s.run(TABS) == ['Image', 'Color'], r.s.run(TABS))
    select(r, adjustment)
    r.check('an adjustment layer has no tabs, as Color is its only one', r.s.run(TABS) == [], r.s.run(TABS))
    select(r, still['id'])
    r.check('a freeze frame has Video and Color', r.s.run(TABS) == ['Video', 'Color'], r.s.run(TABS))

    for width, height in SIZES:
        tag = f'{width}x{height}'
        resize(r, width, height)
        set_ai(r, False)
        close_all(r)
        step(r, f'{tag}-project', lambda: select(r, None))
        step(r, f'{tag}-video', lambda: select(r, talk['id'], 'video'))
        step(r, f'{tag}-video-animation', lambda: (unfold(r, 'Animation'), show(r, 'Animation')))
        r.s.run("const b = [...document.querySelectorAll('aside[aria-label=Inspector] section button[aria-expanded]')].find((b) => b.querySelector('h3')?.textContent === 'Animation'); b?.getAttribute('aria-expanded') === 'true' && b.click()")
        step(r, f'{tag}-video-folds', lambda: (select(r, talk['id'], 'video'), show(r, 'Crop and shape')))
        step(r, f'{tag}-audio', lambda: select(r, talk['id'], 'audio'))
        step(r, f'{tag}-speed', lambda: select(r, talk['id'], 'speed'))
        step(r, f'{tag}-color', lambda: select(r, talk['id'], 'color'))
        step(r, f'{tag}-title', lambda: select(r, text, 'text'))
        step(r, f'{tag}-title-transform', lambda: select(r, text, 'transform'))
        step(r, f'{tag}-image', lambda: select(r, image, 'video'))
        step(r, f'{tag}-adjustment', lambda: select(r, adjustment))
        step(r, f'{tag}-freeze', lambda: select(r, still['id'], 'video'))
        step(r, f'{tag}-backwards', lambda: select(r, backwards['id'], 'video'))
        bridge = Bridge(r, r.s.run(f'return {ST}.snap.path'))
        try:
            run = bridge.call('begin_run', {'label': 'Tighten the opener'})
            wait(lambda: r.s.run(f'return {ST}.lockShown'), 10)
            step(r, f'{tag}-locked-video', lambda: select(r, talk['id'], 'video'))
            step(r, f'{tag}-locked-project', lambda: select(r, None))
            if tag == '1440x900':
                locked = r.s.run("return [...document.querySelectorAll('aside[aria-label=Inspector] [role=group] button')].every((b) => b.getAttribute('aria-disabled') === 'true' || b.disabled)")
                r.check('while the agent edits, Aspect ratio, Frame rate and Background are locked', locked)
            bridge.call('end_run', {'run_id': run['run_id'], 'action': 'keep'})
            wait(lambda: not r.s.run(f'return {ST}.aiRun'), 10)
        finally:
            bridge.close()
