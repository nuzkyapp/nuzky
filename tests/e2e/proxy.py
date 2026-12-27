import os
import subprocess
import time

from e2e.diagnostics import restart
from e2e.harness import CLI, WINDOWS, changed_share, export, flow, preview_crop, preview_rect, wait, webdriver

TIMED = """const done = arguments[arguments.length - 1];
const api = window.__nuzky.api, took = {};
const timed = (kind) => { const start = performance.now(); return api[kind](arguments[0]).then(() => { took[kind] = Math.round(performance.now() - start); }); };
const later = new Promise((go) => setTimeout(go, 50)).then(() => timed('thumbnail'));
Promise.all([timed('filmstrip'), later]).then(() => done(took));"""


def phone_clip(path, seconds, loops=0):
    """HEVC 10 bit HLG as a phone records it: stored landscape and shown portrait, at a jittered frame rate, repeated
    `loops` more times without encoding it again."""
    stored = path.with_suffix('.stored.mov')
    times = "settb=1/600,setpts='(N*20+eq(mod(N\\,4)\\,1)*7)/600/TB'"
    subprocess.run(['ffmpeg', '-v', 'error', '-y', '-f', 'lavfi', '-i', f'testsrc2=s=2560x1440:r=30:d={seconds}', '-vf',
                    f'{times},scale=out_color_matrix=bt2020nc:out_range=tv,format=yuv420p10le', '-fps_mode', 'vfr',
                    '-enc_time_base', '1/600', '-c:v', 'libx265', '-preset', 'ultrafast', '-x265-params',
                    'log-level=error:colorprim=bt2020:transfer=arib-std-b67:colormatrix=bt2020nc', '-tag:v', 'hvc1',
                    '-video_track_timescale', '600', str(stored)], check=True)
    subprocess.run(['ffmpeg', '-v', 'error', '-y', '-stream_loop', str(loops), '-display_rotation', '-90', '-i', str(stored),
                    '-c', 'copy', str(path)], check=True)


def job(r, status):
    return next((j for j in r.state()['jobs'] if j['kind'] == 'proxy' and j['status'] == status), None)


def copies(r):
    return sorted((r.work / 'cache/nuzky/proxy').glob('*.mp4'))


def rendered(r, seconds, width):
    """The frame the renderer draws from the original file, as export does."""
    png = r.work / f'original-{seconds}.png'
    subprocess.run([str(CLI), 'frame', str(r.saved_project()), str(seconds), str(png), str(width)], env=r.env, check=True,
                   capture_output=True)
    return png


def shown(r, name, size):
    """The preview, screenshotted and scaled to `size`."""
    r.shot(name)
    return preview_crop(r.work / f'{name}.png', preview_rect(r)).resize(size)


def aged(path, days):
    if not path.exists():
        path.write_bytes(b'0' * 1000)
    then = time.time() - days * 24 * 60 * 60
    os.utime(path, (then, then))
    return path


@flow('proxy', 'Heavy phone HEVC previews from a light copy made in the background, which Stop stops, and light HEVC from '
      'the original; export reads the original; copies unused for long go by themselves')
def proxy(r):
    clip, long_clip = r.work / 'phone.mov', r.work / 'phone-long.mov'
    phone_clip(clip, 3)
    phone_clip(long_clip, 6, loops=19)
    r.import_media(clip)
    r.add_clip(clip.name)
    done = wait(lambda: job(r, 'done'), 120)
    r.check('a preview copy of the phone clip is made in the background', done and len(copies(r)) == 1,
            [p.name for p in copies(r)])

    # The preview, now from the copy, shows the frame the renderer draws from the original.
    r.seek(1_500_000)
    time.sleep(1.5)
    changed = changed_share(shown(r, 'preview', (360, 640)), rendered(r, 1.5, 360))
    r.check('the preview from the copy shows the original frame, upright and in its colours', changed < 0.02,
            f'{changed:.2%} of pixels differ')

    # A swapped-in magenta copy shows in the preview, so the preview reads the copy; export still shows the file.
    magenta = r.work / 'magenta.mp4'
    subprocess.run(['ffmpeg', '-v', 'error', '-y', '-f', 'lavfi', '-i', 'color=magenta:s=192x108:r=30:d=4', '-c:v',
                    'libx264', str(magenta)], check=True)
    # The preview lets a decoder go after 5 s unused, so the next frame opens the swapped copy.
    if WINDOWS:
        # Windows refuses to replace a file a decoder holds open, and the preview draws the clip's last frame even past
        # its end. With its track hidden the next frame leaves the idle decoder unused and lets it go.
        name = r.s.run("return window.__nuzky.store.getState().snap.project.tracks.find((t) => t.id === 'main').name")
        toggle = "[...document.querySelectorAll('button')].find((b) => b.getAttribute('aria-label') === arguments[0]).click()"
        r.s.run(toggle, f'Hide {name}')
        time.sleep(6)
        swapped = wait(lambda: r.s.run('window.__nuzky.api.seek(arguments[0])', 1_000_000) or magenta.replace(copies(r)[0])
                       or True, 10)
        r.s.run(toggle, f'Show {name}')
        if not swapped:
            raise RuntimeError('the preview kept its copy open')
    else:
        magenta.replace(copies(r)[0])
        time.sleep(6)
    r.seek(2_000_000)
    time.sleep(1.5)
    centre = shown(r, 'swapped-copy', (360, 640)).getpixel((180, 320))
    r.check('the preview reads the copy', centre[0] > 200 and centre[1] < 60 and centre[2] > 200, centre)
    target = export(r, 'export.mp4')
    exported = r.work / 'export-frame.png'
    subprocess.run(['ffmpeg', '-v', 'error', '-y', '-i', str(target), '-vf', 'select=eq(n\\,60)', '-frames:v', '1',
                    '-update', '1', str(exported)], check=True)
    changed = changed_share(exported, rendered(r, 2, 720))
    r.check('export reads the original, not the copy', changed < 0.002, f'{changed:.3%} of pixels differ')

    # Stop ends a running preparation, leaves nothing behind and is not undone by the next edit.
    r.import_media(long_clip)
    running = wait(lambda: job(r, 'running'), 30, 0.05)
    r.check('the next phone clip gets its copy prepared', running, r.state()['jobs'])
    r.shot('preparing')
    r.s.run("[...document.querySelectorAll('[role=status] button')].find((b) => b.textContent.trim() === 'Stop').click()")
    r.check('Stop ends the preparation within seconds', wait(lambda: job(r, 'cancelled'), 5), r.state()['jobs'])
    leftovers = [p.name for p in (r.work / 'cache/nuzky/proxy').iterdir() if not p.name.endswith('.lock')]
    r.check('a stopped preparation leaves no file behind', len(leftovers) == 1, leftovers)

    # Without a copy the filmstrip decodes the phone file itself, which takes a while. The clip's thumbnail, asked for
    # while it does, shows meanwhile instead of leaving the clip empty until the filmstrip is done. Each is timed from
    # its own request, so a late timer in the page cannot fail the check.
    asset = next(a['id'] for a in r.s.run('return window.__nuzky.store.getState().snap.project.assets') if a['name'] == long_clip.name)
    took = webdriver('POST', r.s.path + '/execute/async', {'script': TIMED, 'args': [asset]})
    r.check('the thumbnail does not wait for the filmstrip', took['thumbnail'] < took['filmstrip'] / 2, took)
    r.add_clip(long_clip.name)
    time.sleep(3)
    r.check('the next edit does not start the stopped preparation again', not job(r, 'running'), r.state()['jobs'])

    # A video the computer plays smoothly gets no copy.
    light = r.work / 'light.mp4'
    subprocess.run(['ffmpeg', '-v', 'error', '-y', '-f', 'lavfi', '-i', 'testsrc2=s=320x180:r=30:d=3', '-pix_fmt', 'yuv420p',
                    '-c:v', 'libx265', '-preset', 'ultrafast', '-x265-params', 'log-level=error:keyint=15', '-tag:v', 'hvc1',
                    str(light)], check=True)
    before = copies(r)
    r.import_media(light)
    folder = r.work / 'cache/nuzky/proxy'
    found = wait(lambda: list(folder.glob(f'{light.stat().st_size}-*.plays.json')), 30)
    r.check('a light HEVC video plays from the original, without a copy', found and copies(r) == before,
            [p.name for p in folder.iterdir()])
    r.check('nothing shows an error', not r.errors(), r.errors())

    # When Nuzky starts, the copy no project used for long goes; the open project's and a file of the user's stay.
    r.wait_saved()
    [own] = copies(r)
    aged(own, 50)
    forgotten = aged(folder / '9-9-0123456789abcdef.v2.mp4', 50)
    foreign = aged(folder / 'holiday.mp4', 50)
    restart(r)
    r.check('a copy unused for 50 days goes when Nuzky starts', wait(lambda: not forgotten.exists(), 20))
    r.check("the open project's copy and other files stay", own.exists() and foreign.exists())
    foreign.unlink()

    # A copy that went is made again when its project opens, as this video needs it.
    own.unlink()
    restart(r)
    r.check('a removed copy is made again when its project opens', wait(own.exists, 120), [p.name for p in copies(r)])
    r.shot('reopened')
    r.check('nothing shows an error after opening again', not r.errors(), r.errors())
