import json
import os
import subprocess
import time

from e2e.export import CAPSULE, EXPORTS, start_export
from e2e.harness import FIXTURES, WINDOW, flow, wait
from e2e.home import resize

DIALOG = "return document.querySelector('[role=dialog]')?.innerText ?? ''"
ADVANCED = """return (([b]) => b && {open: b.getAttribute('aria-expanded') === 'true', text: b.textContent})(
  [...document.querySelectorAll('[role=dialog] button[aria-expanded]')].filter((b) => b.textContent.startsWith('Advanced')))"""
TOGGLE = "[...document.querySelectorAll('[role=dialog] button[aria-expanded]')].find((b) => b.textContent.startsWith('Advanced')).click()"
FORMATS = """return [...document.querySelectorAll('[role=menu][aria-label=Format] [role=menuitemradio]')]
  .map((i) => ({text: i.textContent, disabled: i.getAttribute('aria-disabled') === 'true', reason: i.title}))"""
OPEN_FORMATS = "document.querySelector(\"[role=dialog] button[aria-label^='Format:']\").click()"
PICK = """[...document.querySelectorAll('[role=menu][aria-label=Format] [role=menuitemradio]')]
  .find((i) => i.textContent.startsWith(arguments[0])).click()"""
GROUP = """return (([g]) => g && {on: g.querySelector('[aria-pressed=true]')?.textContent ?? null,
    disabled: g.querySelector('button').getAttribute('aria-disabled') === 'true', reason: g.querySelector('button').title})(
  [...document.querySelectorAll(`[role=dialog] [role=group][aria-label='${arguments[0]}']`)])"""
PRESS = """[...document.querySelectorAll(`[role=dialog] [role=group][aria-label='${arguments[0]}'] button`)]
  .find((b) => b.textContent === arguments[1]).click()"""
FITS = """return (({top, bottom}) => top >= 0 && bottom <= innerHeight)(document.querySelector('[role=dialog]').getBoundingClientRect())
  && [...document.querySelectorAll('[role=dialog] button')].some((b) => b.textContent.trim() === 'Export' && b.getBoundingClientRect().bottom <= innerHeight)"""
SEEN = """return ((g) => g.getBoundingClientRect().bottom <= g.closest('.overflow-y-scroll').getBoundingClientRect().bottom + 1)(
  document.querySelector(`[role=dialog] [role=group][aria-label='${arguments[0]}']`))"""
TYPE = """(() => { const i = document.querySelector("[role=dialog] input[aria-label^='Bit rate']"); i.focus();
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(i, arguments[0]);
  i.dispatchEvent(new Event('input', {bubbles: true})); i.blur(); })()"""


def broken(r):
    """The hardware encoder stops after a second of video, as one does whose driver restarts."""
    r.env['NUZKY_BREAK_HARDWARE_ENCODER'] = '30'


def pick(r, name):
    r.s.run(OPEN_FORMATS)
    wait(lambda: r.s.run(FORMATS), 5)
    r.s.run(PICK, name)
    wait(lambda: not r.s.run(FORMATS), 5)


def save(r, target):
    """Points the dialog at `target`, allows replacing a file there and presses Export; returns the file name it showed."""
    offered = r.s.run("return document.getElementById('export-file-name')?.parentElement.parentElement.textContent ?? null")
    r.exporting = start_export(r, target)
    return offered


def group(r, name, settled=lambda g: True):
    return wait(lambda: (g := r.s.run(GROUP, name)) and settled(g) and g, 10) or r.s.run(GROUP, name)


DIALOG_BUTTON = """const b = [...document.querySelectorAll('[role=dialog] button')].find((b) => b.textContent.trim() === arguments[0]);
b?.click(); return !!b"""


def exported(r):
    job = r.exporting and wait(lambda: (j := r.s.run('return window.__nuzky.store.getState().jobs[arguments[0]] ?? null', r.exporting)) and j['status'] != 'running' and j, 300)
    return job or {}


def retried(r):
    """Presses Retry and returns the job it started once it ends."""
    before = r.s.run(EXPORTS)
    r.s.run(DIALOG_BUTTON, 'Retry')
    r.exporting = wait(lambda: next((i for i in r.s.run(EXPORTS) if i not in before), None), 15)
    return exported(r)


def shown_format(r):
    return r.s.run("return document.querySelector(\"[role=dialog] button[aria-label^='Format:']\")?.getAttribute('aria-label') ?? null")


def video(path):
    probe = subprocess.run(['ffprobe', '-v', 'error', '-count_packets', '-show_entries', 'stream=codec_name,codec_tag_string,pix_fmt,nb_read_packets',
                            '-of', 'json', str(path)], capture_output=True, text=True).stdout
    return json.loads(probe or '{}').get('streams', [])


@flow('export_formats', 'Under Advanced the export writes HEVC, AV1 and ProRes with a transparent background, takes a bit rate '
      'and says about how big the file gets, and when the hardware encoder fails partway it finishes in software and says so',
      before=broken)
def export_formats(r):
    r.import_media(FIXTURES / 'talk.mp4')
    r.add_clip('talk.mp4')
    clip = r.track()[0]
    r.s.call("window.__nuzky.store.getState().edit({type: 'updateClip', clipId: arguments[0], transform: arguments[1]})", clip['id'],
             {'x': 0, 'y': 0, 'scale': 0.6, 'rotation': 0, 'opacity': 1})
    r.check('the clip leaves part of the canvas free', not r.errors(), r.errors())
    r.key('e', ctrlKey=True)
    wait(lambda: r.s.run(DIALOG), 5)
    fold = wait(lambda: r.s.run(ADVANCED), 5)
    r.check('Advanced is folded, says what is in it, and the export starts as H.264', fold and not fold['open']
            and 'Bit rate, encoder' in fold['text'] and shown_format(r) == 'Format: MP4 · H.264 · AAC', [fold, r.s.run(DIALOG)[:200]])
    r.shot('formats-folded')
    r.s.run(TOGGLE)
    encoder = group(r, 'Encoder', lambda g: 'Looking' not in g['reason'])
    r.check('H.264 stays in software', encoder['on'] == 'Software', encoder)
    r.shot('formats-advanced')
    r.s.run(OPEN_FORMATS)
    items = wait(lambda: r.s.run(FORMATS), 5) or []
    r.check('the formats are listed, each one that cannot be written with its reason', [i['text'].split('MP4')[0].split('MOV')[0] for i in items]
            == ['H.264', 'HEVC', 'AV1', 'ProRes 422', 'ProRes 4444', 'HEVC HDR'] and all(not i['disabled'] or i['reason'] for i in items), items)
    r.shot('formats-menu')
    r.s.run(PICK, 'AV1')

    # A bit rate set by hand takes the quality's place, and the size follows it: 14.33 s at 8 Mbps is about 15 MB.
    r.s.run(PRESS, 'Bit rate', 'Custom')
    wait(lambda: r.s.run("return !!document.querySelector(\"[role=dialog] input[aria-label^='Bit rate']\")"), 5)
    r.s.run(TYPE, '8')
    said = wait(lambda: 'About 15 MB' in r.s.run(DIALOG).replace('\n', ' '), 5)
    r.check('a custom bit rate sets the estimated size and no quality is chosen', said and group(r, 'Quality')['on'] is None,
            [r.s.run(DIALOG), group(r, 'Quality')])
    r.shot('formats-bitrate')
    if resize(r, 1024, 640):
        r.check('at the smallest window the dialog fits with its buttons in view', r.s.run(FITS))
        r.s.run(TOGGLE)
        r.s.run(TOGGLE)
        r.check('unfolding Advanced there scrolls it into view', r.s.run(SEEN, 'Encoder'))
        r.shot('formats-small')
        resize(r, *WINDOW)
    r.s.run(PRESS, 'Quality', 'Balanced')
    r.check('choosing a quality takes the bit rate back', group(r, 'Bit rate')['on'] == 'By quality', group(r, 'Bit rate'))

    pick(r, 'ProRes 4444')
    bitrate, quality = group(r, 'Bit rate'), group(r, 'Quality')
    r.check('ProRes 4444 takes no bit rate or quality and says why', bitrate['disabled'] and bitrate['reason'] and quality['disabled'] and quality['reason'],
            [bitrate, quality])
    r.shot('formats-transparent')
    hardware = group(r, 'Encoder', lambda g: 'Looking' not in g['reason'])['on'] == 'Hardware'
    target = r.work / 'title.mov'
    offered = save(r, target)
    r.check('the file name ends in .mov', offered and offered.endswith('.mov'), offered)
    if hardware:
        r.check('the progress says that the hardware encoder failed', wait(lambda: (r.s.run('return window.__nuzky.store.getState().jobs[arguments[0]]', r.exporting) or {}).get('phase') == 'Hardware encoder failed, rendering again', 60), r.s.run(CAPSULE))
        r.shot('formats-again')
    job = exported(r)
    r.check('the export finishes', job.get('status') == 'done', job)
    streams = video(target)
    r.check('the file is ProRes 4444 with alpha, every frame and PCM sound', [s['codec_name'] for s in streams] == ['prores', 'pcm_s24le']
            and streams[0]['codec_tag_string'] == 'ap4h' and abs(int(streams[0]['nb_read_packets']) - clip['durationUs'] * 30 / 1e6) < 1, streams)
    alpha = subprocess.run(['ffmpeg', '-v', 'error', '-i', str(target), '-vf', 'alphaextract,format=gray', '-frames:v', '1', '-f', 'rawvideo', '-'],
                           capture_output=True).stdout
    r.check('the free canvas is see-through and the clip is not', alpha and alpha[0] == 0 and alpha[len(alpha) // 2 + 540] == 255,
            [alpha[:1], len(alpha)])
    if hardware:
        r.check('the finished export says it was encoded in software', 'encoded in software' in (job.get('message') or ''), job)
    r.shot('formats-done')
    r.key('Escape')
    wait(lambda: not r.s.run(DIALOG), 5)

    r.key('e', ctrlKey=True)
    wait(lambda: r.s.run(DIALOG), 5)
    r.s.run("[...document.querySelectorAll('[role=dialog] button')].find((b) => b.getAttribute('aria-label')?.startsWith('Preset:')).click()")
    wait(lambda: r.s.run("return !!document.querySelector('[role=menu][aria-label=Preset]')"), 5)
    r.s.run("[...document.querySelectorAll('[role=menu][aria-label=Preset] [role=menuitemradio]')].find((i) => i.textContent.startsWith('Reels')).click()")
    time.sleep(0.3)
    r.check('a preset goes back to H.264', shown_format(r) == 'Format: MP4 · H.264 · AAC', shown_format(r))

    # A reel starts in H.264 whatever format this computer remembers. The dialog is closed while it exports, and the export
    # fails once its folder takes no files.
    pick(r, 'ProRes 422')
    r.key('Escape')
    wait(lambda: not r.s.run(DIALOG), 5)
    r.s.run("window.__nuzky.store.setState({exportOpen: true, exportPreset: 'reels'})")
    wait(lambda: r.s.run(DIALOG), 5)
    folder = r.work / 'reel'
    folder.mkdir()
    reel = folder / 'reel.mp4'
    save(r, reel)
    wait(lambda: any(folder.iterdir()), 20, 0.05)
    os.chmod(folder, 0o500)
    job = exported(r)
    os.chmod(folder, 0o700)
    r.check('the export of the reel fails while the dialog is closed', job.get('status') == 'failed' and not r.s.run(DIALOG), job)
    r.key('e', ctrlKey=True)
    wait(lambda: 'Export failed' in r.s.run(DIALOG), 5)
    r.check('opened again, the dialog names the format of the reel, not the remembered one', shown_format(r) == 'Format: MP4 · H.264 · AAC', shown_format(r))
    r.shot('formats-reopened')
    job = retried(r)
    r.check('and Retry writes it in that format', job and [s['codec_name'] for s in video(reel)] == ['h264', 'aac'], [r.s.run(DIALOG)[:300], video(reel) if reel.exists() else None])
    r.key('Escape')
    wait(lambda: not r.s.run(DIALOG), 5)
    r.key('e', ctrlKey=True)
    wait(lambda: r.s.run(DIALOG), 5)
    r.check('the next export starts from the remembered format again', 'ProRes 422' in r.s.run(DIALOG), r.s.run(DIALOG)[:200])
