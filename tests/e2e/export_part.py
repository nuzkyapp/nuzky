import json
import subprocess
import time
from pathlib import Path

from e2e.export import sound_of
from e2e.harness import CLI, FIXTURES, LINUX, changed_share, flow, wait

DIALOG = "return document.querySelector('[role=dialog]')?.textContent ?? ''"
EXPORT = "[...document.querySelectorAll('[role=dialog] button')].find((b) => b.textContent === 'Export…')"
PRESSED = "return document.querySelector(`[role=dialog] [aria-label='${arguments[0]}'] [aria-pressed=true]`)?.textContent"
PART = "document.querySelector('[role=dialog] [aria-label=Range] [data-seg=part]').click()"
CHECKBOX = """const box = [...document.querySelectorAll('[role=dialog] input[type=checkbox]')]
  .find((b) => b.closest('label')?.textContent.includes(arguments[0]));
return box && {disabled: box.disabled, title: box.closest('label').title || box.title}"""
WHOLE_ONLY = 'Saved only with the whole video.'


def value(r, label):
    return r.s.run('return document.querySelector(`input[aria-label="${arguments[0]}"]`)?.value ?? null', label)


def type_time(r, label, text, blur=True):
    r.s.run("""const input = document.querySelector(`input[aria-label="${arguments[0]}"]`); input.focus();
const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
set.call(input, arguments[1]); input.dispatchEvent(new Event('input', {bubbles: true})); if (arguments[2]) input.blur();""", label, text, blur)


def open_dialog(r, audio=False):
    r.key('e', ctrlKey=True)
    wait(lambda: r.s.run(DIALOG), 5)
    time.sleep(0.5)  # the dialog fades in over 200 ms
    if audio:
        r.s.run("document.querySelector('[role=dialog] [data-seg=audio]').click()")
        wait(lambda: 'Export audio' in r.s.run(DIALOG), 5)


def export_to(r, target):
    count = r.s.run('window.__nuzky.answerNextSave(arguments[0]); return window.__nuzky.savesAsked.length', str(target))
    r.s.run(f'{EXPORT}.click()')
    offered = wait(lambda: r.s.run('return window.__nuzky.savesAsked[arguments[0]] ?? null', count), 5)
    job = wait(lambda: (j := r.s.run('const s = window.__nuzky.store.getState(); return s.exportJobId && s.jobs[s.exportJobId] || null'))
               and j['status'] != 'running' and j, 300)
    return offered, job


def close_dialog(r):
    r.key('Escape')
    wait(lambda: not r.s.run(DIALOG), 5)


def without_videos_folder(r):
    """On Linux, a system such as a minimal Arch, which names no Videos folder."""
    r.env['XDG_CONFIG_HOME'] = str(r.work / 'config')


@flow('export_part', 'Range › Part in the export dialog saves only a part of the timeline, starting from the playhead or the '
      'selected clips or typed times, as a video that shows and plays what the timeline does there, its cut, title and '
      'music included, and as the sound alone of those very samples; .srt and chapters stay with the whole video and '
      'Esc puts a typed time back', before=without_videos_folder)
def export_part(r):
    r.import_media(FIXTURES / 'talk.mp4', FIXTURES / 'portrait.mp4', FIXTURES / 'music.mp3')
    r.add_clip('talk.mp4')
    r.add_clip('portrait.mp4')
    edit = 'window.__nuzky.store.getState().edit(arguments[0])'
    r.check('a cut applies', r.s.call(edit, {'type': 'rippleDeleteRanges', 'ranges': [{'startUs': 3_000_000, 'endUs': 4_500_000}]})['ok'])
    length = sum(c['durationUs'] for c in r.track())
    r.s.call(edit, {'type': 'addText', 'startUs': 12_000_000, 'text': 'PART', 'style': {'fontSize': 200, 'color': '#ffffff'}})
    title = wait(lambda: next((c for t in r.state()['tracks'] for c in t['clips'] if c['text'] == 'PART'), None), 10)
    r.s.call(edit, {'type': 'trimClip', 'clipId': title['id'], 'startUs': 12_000_000, 'durationUs': 4_000_000, 'sourceInUs': None})
    music = r.s.run("return window.__nuzky.store.getState().snap.project.assets.find((a) => a.name === 'music.mp3').id")
    r.s.call(edit, {'type': 'addClip', 'assetId': music, 'startUs': 0, 'trackId': None})
    song = wait(lambda: next((c for t in r.state()['tracks'] for c in t['clips'] if c['assetId'] == music), None), 10)
    r.s.call(edit, {'type': 'trimClip', 'clipId': song['id'], 'startUs': 0, 'durationUs': length, 'sourceInUs': None})
    r.s.call(edit, {'type': 'updateClip', 'clipId': song['id'], 'volume': 0.5})
    cut = r.track()[-1]['startUs']
    r.check('the timeline is the cut talk, then the portrait clip, a title over the cut and music under both',
            12_000_000 < cut < 15_000_000 and wait(lambda: r.s.run('return window.__nuzky.store.getState().snap.project.tracks.length') >= 3, 5),
            [cut, length, r.track()])

    # No clip selected: Part starts at the playhead and runs 10 s.
    r.s.run('window.__nuzky.store.getState().select([])')
    r.seek(4_000_000)
    open_dialog(r)
    whole = r.s.run(PRESSED, 'Range')
    r.s.run(PART)
    shown = wait(lambda: value(r, 'Start of the part'), 5)
    dialog = r.s.run(DIALOG)
    r.check('the dialog opens on Whole video; Part starts at the playhead and lasts 10 s, which the line under the title says',
            whole == 'Whole video' and shown == '0:04.00' and value(r, 'End of the part') == '0:14.00'
            and '10.0 s' in dialog and '00:10.00' in dialog, [whole, shown, value(r, 'End of the part'), dialog[:200]])
    srt, chapters = r.s.run(CHECKBOX, '.srt'), r.s.run(CHECKBOX, '.chapters.txt')
    r.check('with Part the .srt and chapters files are disabled with the reason',
            srt and chapters and srt['disabled'] and chapters['disabled'] and srt['title'] == chapters['title'] == WHOLE_ONLY,
            [srt, chapters])
    time.sleep(0.3)  # the segmented control's thumb slides over 120 ms
    r.shot('export-part-from-playhead')

    type_time(r, 'Start of the part', '0:07', blur=False)
    r.key('Escape')
    r.check('Esc in a time being typed puts the time back and keeps the dialog',
            wait(lambda: value(r, 'Start of the part') == '0:04.00', 3) and r.s.run(DIALOG), value(r, 'Start of the part'))
    type_time(r, 'End of the part', '0:13.98')
    r.check('a typed hundredth is kept', wait(lambda: value(r, 'End of the part') == '0:13.98', 3), value(r, 'End of the part'))
    type_time(r, 'Start of the part', '11.5')
    type_time(r, 'End of the part', '0:15')
    typed = wait(lambda: '3.5 s' in (d := r.s.run(DIALOG)) and d, 5)
    r.check('typed times set the part, its length and the line under the title',
            typed and value(r, 'Start of the part') == '0:11.50' and value(r, 'End of the part') == '0:15.00' and '00:03.50' in typed,
            [value(r, 'Start of the part'), value(r, 'End of the part'), (typed or '')[:200]])
    r.shot('export-part-typed')

    target = r.work / 'part.mp4'
    if LINUX:
        # What Nuzky 0.1.22 remembers from an AppImage's failed export.
        r.s.run("""localStorage.setItem('nuzky.exportFolders', JSON.stringify({'': '/tmp/.mount_Nuzky_fCMAaf/usr'}))""")
    offered, job = export_to(r, target)
    r.check('Export… names the file after the project and the part', offered and offered.endswith('0m11s-0m15s.mp4'), offered)
    if LINUX:
        r.check('without a Videos folder Export… starts in the home folder, not in the AppImage it once failed in', offered and Path(offered).parent == Path.home(), offered)
    r.check('the part exports', job and job['status'] == 'done' and target.exists(), job)
    r.shot('export-part-done')
    probe = json.loads(subprocess.run(['ffprobe', '-v', 'error', '-show_entries', 'stream=codec_type,nb_frames,duration,r_frame_rate',
                                       '-of', 'json', str(target)], capture_output=True, text=True, check=True).stdout)['streams']
    video = next(s for s in probe if s['codec_type'] == 'video')
    audio = next(s for s in probe if s['codec_type'] == 'audio')
    r.check('the file is the part long: 105 frames at 30 fps, 3.5 s of picture and sound',
            video['r_frame_rate'] == '30/1' and video['nb_frames'] == '105' and abs(float(video['duration']) - 3.5) < 0.001
            and abs(float(audio['duration']) - 3.5) < 0.03, probe)
    # The first and last frames of the file are the frames the engine draws at 11.5 s and 14.967 s of the timeline.
    for index, seconds in [(0, '11.5'), (104, '14.966667')]:
        engine, exported = r.work / f'frame-engine-{index}.png', r.work / f'frame-part-{index}.png'
        subprocess.run([str(CLI), 'frame', str(r.saved_project()), seconds, str(engine), '1080'], env=r.env, check=True, capture_output=True)
        subprocess.run(['ffmpeg', '-v', 'error', '-y', '-i', str(target), '-vf', f'select=eq(n\\,{index})', '-frames:v', '1',
                        '-update', '1', str(exported)], check=True)
        changed = changed_share(engine, exported)
        r.check(f'frame {index} of the part is the timeline at {seconds} s', changed < 0.002, f'{changed:.3%} of pixels differ')
    opening = r.work / 'frame-engine-start.png'
    subprocess.run([str(CLI), 'frame', str(r.saved_project()), '0', str(opening), '1080'], env=r.env, check=True, capture_output=True)
    differs = changed_share(opening, r.work / 'frame-part-0.png')
    r.check('and not the opening of the video', differs > 0.01, f'{differs:.3%} of pixels differ')
    close_dialog(r)

    # The sound alone of a part from 4.1 s, a time that is no whole number of microseconds as a float, is the
    # timeline's sound from there, sample for sample.
    open_dialog(r, audio=True)
    r.check('reopened, the dialog is on Whole video again', r.s.run(PRESSED, 'Range') == 'Whole video', r.s.run(PRESSED, 'Range'))
    whole_wav = r.work / 'whole.wav'
    _, whole_job = export_to(r, whole_wav)
    close_dialog(r)
    open_dialog(r, audio=True)
    r.s.run(PART)
    wait(lambda: value(r, 'Start of the part'), 5)
    type_time(r, 'Start of the part', '4.1')
    type_time(r, 'End of the part', '7.6')
    wait(lambda: '3.5 s' in r.s.run(DIALOG), 5)
    r.shot('export-part-audio')
    part_wav = r.work / 'part.wav'
    offered, part_job = export_to(r, part_wav)
    close_dialog(r)
    ok = whole_job and whole_job['status'] == 'done' and part_job and part_job['status'] == 'done'
    whole_sound, part_sound = (sound_of(whole_wav), sound_of(part_wav)) if ok else ([], [])
    expected = whole_sound[4_100_000 * 48 // 1000 * 2:7_600_000 * 48 // 1000 * 2]
    worst = max((abs(a - b) for a, b in zip(part_sound, expected)), default=1)
    loud = max((abs(v) for v in part_sound), default=0)
    r.check('the sound alone of the part holds 3.5 s of the timeline\'s own samples from 4.1 s, talk and music',
            ok and offered and offered.endswith('0m04s-0m07s.wav') and len(part_sound) == 168_000 * 2 and worst < 1e-4 and loud > 0.05,
            [whole_job, part_job, offered, len(part_sound), worst, loud])

    # A selected clip: Part starts as the time it takes on the timeline.
    r.focus_clip(title['id'])
    open_dialog(r)
    r.s.run(PART)
    picked = wait(lambda: (value(r, 'Start of the part'), value(r, 'End of the part')), 5)
    r.check('with the title selected Part is the title\'s time, 12 s to 16 s', picked == ('0:12.00', '0:16.00'), picked)
    r.shot('export-part-selection')
    close_dialog(r)
