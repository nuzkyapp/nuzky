"""Exporting a video whose clip has a background while the person model is missing, as after the update that changed
the model: the export dialog says that the export downloads it first, Export downloads it from a loopback server as
the export's first step, with Cancel in the export capsule's popover stopping it, then finds the person and writes the
colour behind her. An export stopped while it finds the person leaves the paused preview finding her too, so it shows
the colour."""
import json
import time

from e2e.background import FACE, ROOM, SOURCE, frame_of, frames, green, select
from e2e.export import save_as
from e2e.harness import MODELS, flow, preview_rect, wait
from e2e.speech_model import Models

MODEL = 'rvm-mobilenetv3.onnx'
URL = '/github.com/PeterL1n/RobustVideoMatting/releases/download/v1.0.0/rvm_mobilenetv3_fp32.onnx'
DIALOG = "return document.querySelector('[role=dialog]')?.innerText ?? ''"
BUTTON = "[...document.querySelectorAll('[role=dialog][aria-labelledby=export-title] button')].find((b) => b.textContent.trim() === arguments[0])"
POPOVER_CANCEL = "[...document.querySelectorAll('[role=dialog][aria-label=Export] button')].find((b) => b.textContent.trim() === 'Cancel')"
JOB = "return Object.values(window.__nuzky.store.getState().jobs).filter((j) => j.kind === 'export').at(-1) ?? null"
NOTE = 'Export first downloads the person model the backgrounds need (15 MB, once).'


def before(r):
    (r.work / 'data/nuzky/models').mkdir(parents=True, exist_ok=True)
    r.models = Models({URL: MODELS / MODEL})
    r.env['NUZKY_MODEL_URL'] = f'http://127.0.0.1:{r.models.http.server_port}'


def cancel(r):
    """Cancel in the export capsule's popover, which a running export may have opened already."""
    if not r.s.run(f'return !!{POPOVER_CANCEL}'):
        r.s.run("document.querySelector('header [data-export-capsule]').click()")
    wait(lambda: r.s.run(f'return !!{POPOVER_CANCEL}'), 5)
    r.s.run(f'{POPOVER_CANCEL}.click()')


def open_dialog(r):
    r.key('e', ctrlKey=True)
    shown = wait(lambda: r.s.run(DIALOG), 5)
    time.sleep(0.5)  # the dialog fades in over 200 ms
    return shown


def export(r, target):
    """Exports to `target` from the open dialog and waits until its job reports, so JOB is that export."""
    count = "return Object.values(window.__nuzky.store.getState().jobs).filter((j) => j.kind === 'export').length"
    before = r.s.run(count)
    save_as(r, target)
    r.s.run(f'{BUTTON}.click()', 'Export')
    wait(lambda: r.s.run(count) > before, 15)


@flow('export_background_model', 'A video with a background exports while the person model is missing: the dialog says '
      'the export downloads it first, Cancel stops the download, and the next export downloads it, finds the '
      'person and has the background, as the preview then shows', before=before)
def export_background_model(r):
    if not SOURCE.exists():
        raise RuntimeError('tmp-test/talking-head.mov is missing: run scripts/fixtures.sh')
    installed = r.work / 'data/nuzky/models' / MODEL
    r.import_media(SOURCE)
    r.add_clip('talking-head.mov')
    clip = r.track()[0]
    edited = r.s.call("window.__nuzky.store.getState().edit({type: 'updateClip', clipId: arguments[0], background: arguments[1]})",
                      clip['id'], {'type': 'color', 'color': '#00ff00'})
    r.check('the clip gets a green background', edited['ok'], edited)
    select(r, [])
    # Paused here from now on, so only the app redraws the preview.
    r.seek(4_000_000)

    needed = r.s.call('window.__nuzky.api.exportModels(arguments[0]).then((m) => JSON.stringify(m))', r.state()['epoch'])
    r.check('the app knows the export needs the 15 MB person model',
            needed['ok'] and json.loads(needed['value']) == {'background': True, 'eyes': False, 'sizeMb': 15}, needed)
    r.check('Ctrl+E opens the export dialog', open_dialog(r))
    r.check('the dialog says the export downloads the person model first, with its size',
            wait(lambda: NOTE in r.s.run(DIALOG), 10), r.s.run(DIALOG))
    r.check('Export stays available', r.s.run(f"return {BUTTON}?.getAttribute('aria-disabled') !== 'true'", 'Export'))
    r.shot('export-needs-model')

    # Slow enough that the download is on screen and can be stopped.
    r.models.rate = 1_500_000
    export(r, r.work / 'stopped.mp4')
    phase = lambda: (r.s.run(JOB) or {}).get('phase') or ''
    downloading = wait(lambda: phase().startswith('Downloading the person model') and (r.s.run(JOB) or {}).get('progress', 0) > 0.1, 15, 0.1)
    r.check('Export first downloads the person model, with its progress', downloading, r.s.run(JOB))
    r.shot('export-downloading')
    cancel(r)
    job = wait(lambda: (j := r.s.run(JOB)) and j['status'] != 'running' and j, 10, 0.1)
    r.check('Cancel stops the download and writes nothing', job and job['status'] == 'cancelled'
            and not installed.exists() and not (r.work / 'stopped.mp4').exists(), job)
    r.check('the dialog still says the export downloads the model', open_dialog(r) and wait(lambda: NOTE in r.s.run(DIALOG), 5), r.s.run(DIALOG))

    r.models.rate = 0
    asked = len(r.models.requests)
    export(r, r.work / 'stopped-finding.mp4')
    finding = wait(lambda: phase().startswith('Finding the person'), 60, 0.05)
    cancel(r)
    job = wait(lambda: (j := r.s.run(JOB)) and j['status'] != 'running' and j, 10, 0.1)
    r.check('the next export downloads the rest of the model and Cancel stops it while it finds the person',
            finding and job and job['status'] == 'cancelled' and installed.exists()
            and installed.stat().st_size == (MODELS / MODEL).stat().st_size, job)
    r.check('the download continues where Cancel stopped it', any(q['range'] for q in r.models.requests[asked:]),
            r.models.requests[asked:])
    mattes = "return Object.values(window.__nuzky.store.getState().jobs).filter((j) => j.kind === 'matte').map((j) => j.status)"
    r.check('the preview goes on finding the person', wait(lambda: r.s.run(mattes), 10), r.s.run(mattes))
    r.check('and finishes it', wait(lambda: (m := r.s.run(mattes)) and all(s != 'running' for s in m), 120, 0.2), r.s.run(mattes))
    r.key('Escape')
    wait(lambda: not r.s.run(DIALOG), 5)
    time.sleep(1.5)
    rect = preview_rect(r)
    r.shot('preview-after-stopped-export')
    shown = frame_of(r.work / 'preview-after-stopped-export.png', rect)
    share = min(float(green(shown[a]).mean()) for a in ROOM)
    r.check('the paused preview shows the green background without being moved', share > 0.9, round(share, 4))

    target = r.work / 'green.mp4'
    r.check('the export dialog opens again', open_dialog(r))
    export(r, target)
    job = wait(lambda: (j := r.s.run(JOB)) and j['status'] != 'running' and j, 180, 0.2)
    r.check('the next export finishes', job and job['status'] == 'done', job)
    time.sleep(0.4)
    r.shot('export-done')
    r.check('the export dialog opened after it does not offer the download again', open_dialog(r) and NOTE not in r.s.run(DIALOG), r.s.run(DIALOG))

    keyed = frames(target)
    corners = min(float(green(f[a]).mean()) for f in keyed[::15] for a in ROOM)
    face = max(float(green(f[FACE]).mean()) for f in keyed[::15])
    r.check('the exported video has green behind her and none on her face', corners > 0.97 and face < 0.01,
            {'room green': round(corners, 4), 'face green': round(face, 4)})

    r.key('Escape')
    wait(lambda: not r.s.run(DIALOG), 5)
    r.check('the dialog opened again offers no download', open_dialog(r) and NOTE not in r.s.run(DIALOG), r.s.run(DIALOG))
    r.key('Escape')
    r.check('no error toast', not r.errors(), r.errors())
