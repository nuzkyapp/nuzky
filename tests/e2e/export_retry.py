"""A failed export and its Retry when something else is open by then. Each finished file is made first and then exported
over, as the save dialog allows, into a folder that stops taking files, so the export fails and the finished file stays."""
import subprocess

from e2e.export import EXPORT, EXPORTS, save_as
from e2e.export_formats import DIALOG, DIALOG_BUTTON, exported, retried, save
from e2e.export_part import PART, PRESSED, close_dialog, open_dialog
from e2e.harness import FIXTURES, Bridge, deny, flow, wait
from e2e.home import make
from e2e.timelines import CHECK, CLICK, go, opened, pick

DETAILS = "const b = [...document.querySelectorAll('button')].find((b) => b.textContent.trim() === 'Details'); b?.click(); return !!b"
OFFERED = "return [...document.querySelectorAll('[role=dialog] button')].map((b) => b.textContent.trim())"
SIDE = "document.querySelector(`[role=dialog] [data-seg=${arguments[0]}]`).click()"
SWITCH = 'window.__nuzky.openProject({path: arguments[0], name: arguments[1]})'


def seconds(path):
    said = subprocess.run(['ffprobe', '-v', 'error', '-show_entries', 'format=duration', '-of', 'csv=p=0', str(path)],
                          capture_output=True, text=True).stdout.strip()
    return round(float(said or 0))


def projects(r):
    r.talk = make(r, 'talk.nuzky', 'Talk', [FIXTURES / 'talk.mp4'], 1)
    r.other = make(r, 'other.nuzky', 'Other', [FIXTURES / 'portrait.mp4'], 2)


@flow('export_retry', 'A failed export is tried again only from the project and the timeline it was of: with another one open, '
      'the dialog says whose export it was and has no Retry, and the finished file under its name stays as it was; the same '
      'for several timelines at once, for a file for another editor and for the export of an agent', before=projects)
def export_retry(r):
    def show(path, name):
        r.s.run(SWITCH, str(path), name)
        if not wait(lambda: r.s.run('return window.__nuzky.store.getState().snap?.path') == str(path), 15):
            raise RuntimeError(f'{name} did not open')
        r.s.run("window.__nuzky.store.setState({view: 'editor'})")

    def finished(folder, target, both=False):
        """Exports to `target` and returns what is in the folder then."""
        folder.mkdir()
        open_dialog(r)
        if both:
            r.s.run(CHECK, 'Timeline 1')
        save(r, target)
        job = exported(r)
        r.check(f'{folder.name}: the first export is finished', job.get('status') == 'done', job)
        return {f: f.read_bytes() for f in folder.iterdir()}

    def fails(folder, target, both=False):
        """Exports over `target` again, closes the dialog meanwhile and has the folder take no more files."""
        there = len(list(folder.iterdir()))
        open_dialog(r)
        if both:
            r.s.run(CHECK, 'Timeline 1')
            save_as(r, target)
            before = r.s.run(EXPORTS)
            r.s.run(f'{EXPORT}.click()')
            wait(lambda: r.s.run(DIALOG_BUTTON, 'Replace'), 5)
            r.exporting = wait(lambda: next((i for i in r.s.run(EXPORTS) if i not in before), None), 15)
        else:
            save(r, target)
        wait(lambda: len(list(folder.iterdir())) > there, 20, 0.05)
        allow = deny(folder, 0o500)
        job = exported(r)
        allow()
        r.check(f'{folder.name}: exporting over it fails while the dialog is closed', job.get('status') == 'failed' and not r.s.run(DIALOG), job)

    def kept(what, files, whose):
        """The dialog on the failure, with something else open: a Retry there would write that under the name of `files`."""
        said, offered = r.s.run(DIALOG), r.s.run(OFFERED)
        r.shot(what)
        r.check(f'{what}: the dialog says whose export failed and offers only a new name', whose in said and 'Export' in offered
                and not {'Retry', 'Replace'} & set(offered), [said, offered])
        if r.s.run(DIALOG_BUTTON, 'Retry'):
            wait(lambda: 'Saved' in r.s.run(DIALOG), 60)
        r.check(f'{what}: the finished file is as it was', {f: f.read_bytes() for f in files} == files, {f.name: seconds(f) for f in files})

    show(r.talk, 'Talk')
    single = r.work / 'single'
    files = finished(single, single / 'talk.mp4')
    length = seconds(single / 'talk.mp4')
    fails(single, single / 'talk.mp4')
    show(r.other, 'Other')
    wait(lambda: r.s.run(DETAILS), 5)
    wait(lambda: 'Export failed' in r.s.run(DIALOG), 5)
    kept('another-project', files, 'This was an export of “Talk”')
    show(r.talk, 'Talk')
    back = wait(lambda: 'Retry' in r.s.run(OFFERED), 5)
    r.check('its own project open again, Retry writes it', back and retried(r).get('status') == 'done' and seconds(single / 'talk.mp4') == length,
            [r.s.run(DIALOG), seconds(single / 'talk.mp4'), length])
    r.shot('own-project')
    close_dialog(r)

    # Another timeline of the same project is another video too.
    r.s.run(CLICK, '[data-new-timeline]')
    pick(r, 'Duplicate in 16:9')
    opened(r, 'Timeline 1 copy')
    go(r, 'Timeline 1')
    files = {single / 'talk.mp4': (single / 'talk.mp4').read_bytes()}
    fails(single, single / 'talk.mp4')
    go(r, 'Timeline 1 copy')
    open_dialog(r)
    kept('another-timeline', files, 'This was an export of the timeline “Timeline 1”')
    close_dialog(r)

    # Both timelines at once.
    several = r.work / 'several'
    files = finished(several, several / 'Trip.mp4', both=True)
    r.check('both timelines have a file of their own', len(files) == 2, list(files))
    fails(several, several / 'Trip.mp4', both=True)
    go(r, 'Timeline 1')
    open_dialog(r)
    r.check('several timelines are tried again from any of them', 'Retry' in r.s.run(OFFERED), r.s.run(OFFERED))
    # A copy of the project has timelines of the same ids, here cut to another length.
    copy = r.s.call('window.__nuzky.api.duplicateProject(arguments[0])', str(r.talk))['value']
    show(copy, 'Talk copy')
    r.s.call('window.__nuzky.store.getState().edit(arguments[0])', {'type': 'rippleDeleteRanges', 'ranges': [{'startUs': 1_000_000, 'endUs': 5_000_000}]})
    kept('several-another-project', files, 'This was an export of “Talk”')
    close_dialog(r)

    # A file for another editor: the dialog stays open while the phone or a double-clicked project opens another one.
    show(r.talk, 'Talk')
    cut = r.work / 'cut'
    cut.mkdir()
    (cut / 'talk.xml').write_text('finished')
    open_dialog(r)
    r.s.run(SIDE, 'timeline')
    allow = deny(cut, 0o500)
    wait(lambda: 'Export…' in r.s.run(OFFERED), 5)
    r.s.run('window.__nuzky.answerNextSave(arguments[0])', str(cut / 'talk.xml'))
    r.s.run(DIALOG_BUTTON, 'Export…')
    failed = wait(lambda: 'Retry' in r.s.run(OFFERED), 10)
    allow()
    r.check('the file for another editor fails with Retry', failed, r.s.run(DIALOG))
    go(r, 'Timeline 1 copy')
    r.check('which waits for its timeline', wait(lambda: 'This was an export of the timeline “Timeline 1”' in r.s.run(DIALOG), 3)
            and 'Retry' not in r.s.run(OFFERED), r.s.run(DIALOG))
    r.shot('cut-another-timeline')
    go(r, 'Timeline 1')
    r.check('and is back with it', wait(lambda: 'Retry' in r.s.run(OFFERED), 3), r.s.run(DIALOG))
    show(r.other, 'Other')
    r.check('with another project open the dialog says whose file it was', wait(lambda: 'This was an export of “Talk”' in r.s.run(DIALOG), 3)
            and 'Retry' not in r.s.run(OFFERED), r.s.run(DIALOG))
    r.shot('cut-another-project')
    if r.s.run(DIALOG_BUTTON, 'Retry'):
        wait(lambda: 'Saved' in r.s.run(DIALOG), 5)
    r.check('cut-another-project: the finished file is as it was', (cut / 'talk.xml').read_text() == 'finished', (cut / 'talk.xml').read_text()[:300])
    close_dialog(r)

    # A part whose export could not even start: another project opens under the dialog, then its own again.
    show(r.talk, 'Talk')
    part = r.work / 'part'
    part.mkdir()
    open_dialog(r)
    r.s.run(PART)
    allow = deny(part, 0o500)
    save(r, part / 'part.mp4')
    failed = wait(lambda: 'Retry' in r.s.run(OFFERED), 20)
    allow()
    show(r.other, 'Other')
    gone = wait(lambda: 'Retry' not in r.s.run(OFFERED), 3)
    show(r.talk, 'Talk')
    back = wait(lambda: r.s.run(PRESSED, 'Range') == 'Part' and 'Retry' in r.s.run(OFFERED), 5)
    r.check('back in its project, Retry of a part writes the part', failed and gone and back and retried(r).get('status') == 'done'
            and seconds(part / 'part.mp4') == 10, [failed, gone, back, seconds(part / 'part.mp4'), r.s.run(DIALOG)])
    close_dialog(r)

    # A cover that could not be saved: the other format is another file, so Retry goes with the format it was of.
    cover = r.work / 'cover'
    cover.mkdir()
    (cover / 'talk cover.png').write_text('finished')
    for format in ('cover_9x16', 'youtube_16x9'):
        r.s.call('window.__nuzky.store.getState().edit(arguments[0])', {'type': 'setThumbnail', 'thumbnail': {'format': format, 'timeUs': 0}})
    open_dialog(r)
    r.s.run(SIDE, 'cover')
    allow = deny(cover, 0o500)
    save(r, cover / 'talk cover.png')
    failed = wait(lambda: 'Retry' in r.s.run(OFFERED), 10)
    allow()
    r.check('the cover fails with Retry', failed, r.s.run(DIALOG))
    r.s.run(SIDE, 'youtube_16x9')
    gone = wait(lambda: 'Retry' not in r.s.run(OFFERED) and 'Export' in r.s.run(OFFERED), 3)
    r.shot('cover-another-format')
    r.check('another format asks for a file of its own', gone and 'Export failed' not in r.s.run(DIALOG)
            and (cover / 'talk cover.png').read_text() == 'finished', r.s.run(DIALOG))
    close_dialog(r)

    # An agent's export writes only new files, of the project it was asked for, and leaves nothing to try again here.
    show(r.talk, 'Talk')
    agent = r.work / 'agent'
    agent.mkdir()
    bridge = Bridge(r, r.talk)
    try:
        refused = str(wait(lambda: _refused(bridge, single / 'talk.mp4'), 5))
        r.check("an agent's export never goes over a finished file", 'OUTPUT_EXISTS' in refused, refused)
        job = bridge.call('export_video', {'path': str(agent / 'talk.mp4'), 'preset': 'reels'})
        wait(lambda: any(agent.iterdir()), 20, 0.05)
        show(r.other, 'Other')
        ended = wait(lambda: (agent / 'talk.mp4').exists() or not any(agent.iterdir()), 60)
        left = [f.name for f in agent.iterdir()]
        r.check("an agent's export writes the project it began in, or nothing", ended and (not left or seconds(agent / 'talk.mp4') == length), [job, left])
        open_dialog(r)
        r.check('and the dialog has no Retry for it', not {'Retry', 'Replace'} & set(r.s.run(OFFERED)), r.s.run(OFFERED))
        r.shot('agent')
    finally:
        bridge.close()


def _refused(bridge, path):
    try:
        return bridge.call('export_video', {'path': str(path), 'preset': 'reels'})
    except RuntimeError as error:
        return error
