"""Export timeline: the cut as a file Premiere Pro, Final Cut Pro, DaVinci Resolve or any OpenTimelineIO editor opens,
its clips naming the original media and its captions beside it as .srt. The dialog lists what stays in Nuzky before
anything is written, remembers the editor, and asks before replacing files."""
import time
import xml.etree.ElementTree as ET
from pathlib import Path

from e2e.export_srt import BUTTON, CLICK, DIALOG, close_dialog, open_dialog, save
from e2e.harness import FIXTURES, flow, wait

TAB = "[...document.querySelectorAll('[role=dialog] [data-seg]')].find((b) => b.textContent.trim() === arguments[0]).click()"
PRESSED = "return [...document.querySelectorAll('[role=dialog] [data-seg][aria-pressed=true]')].map((b) => b.textContent.trim())"
LEFT_OUT = "return [...document.querySelectorAll('[role=dialog] ul[aria-label=\"Stays in Nuzky\"] li')].map((l) => l.innerText.replace(/\\s+/g, ' ').trim())"


def edit(r, command):
    done = r.s.call('window.__nuzky.store.getState().edit(arguments[0])', command)
    if not done['ok']:
        raise RuntimeError(f'{command["type"]}: {done}')


def clip_of(r, name, track_kind=None):
    project = r.state()
    asset = next(a['id'] for a in project['assets'] if a['name'] == name)
    return next(c for t in project['tracks'] if track_kind in (None, t['kind']) for c in t['clips']
                if c['assetId'] == asset)


def before(r):
    # Tauri's Videos folder is ~/Movies on macOS; the save dialog opens there only when it exists.
    (r.work / 'home/Movies').mkdir(parents=True, exist_ok=True)


@flow('export-timeline', 'Export timeline writes the cut for Premiere Pro, Final Cut Pro and DaVinci Resolve or OpenTimelineIO '
      'with the captions beside it as .srt, lists what stays in Nuzky first and asks before replacing files', before=before)
def export_timeline(r):
    folder = r.work / 'exports'
    folder.mkdir()
    r.import_media(FIXTURES / 'talk.mp4', FIXTURES / 'wide.mp4', FIXTURES / 'music.mp3')
    r.add_clip('talk.mp4')
    edit(r, {'type': 'renameProject', 'name': 'Morning routine'})
    talk = clip_of(r, 'talk.mp4')
    edit(r, {'type': 'updateClip', 'clipId': talk['id'], 'volume': 0.6, 'fadeInUs': 300_000})
    wide = next(a['id'] for a in r.state()['assets'] if a['name'] == 'wide.mp4')
    edit(r, {'type': 'addOverlay', 'assetId': wide, 'startUs': 1_000_000, 'durationUs': 1_500_000})
    overlay = clip_of(r, 'wide.mp4')
    edit(r, {'type': 'updateClip', 'clipId': overlay['id'], 'adjust': {'saturation': 0.4}})
    music = next(a['id'] for a in r.state()['assets'] if a['name'] == 'music.mp3')
    edit(r, {'type': 'addClip', 'assetId': music, 'startUs': 0, 'trackId': None})
    song = clip_of(r, 'music.mp3')
    edit(r, {'type': 'trimClip', 'clipId': song['id'], 'startUs': 0, 'durationUs': 3_000_000, 'sourceInUs': 0})
    edit(r, {'type': 'updateClip', 'clipId': song['id'], 'volume': 0.3, 'fadeOutUs': 1_000_000})
    edit(r, {'type': 'addCaptions', 'style': {'fontSize': 60, 'color': '#ffffff'},
             'segments': [{'startUs': 0, 'endUs': 1_000_000, 'text': 'Good morning'}, {'startUs': 1_000_000, 'endUs': 2_000_000, 'text': 'here we go'}]})
    edit(r, {'type': 'addText', 'startUs': 500_000, 'text': 'Day one', 'style': {'fontSize': 80, 'color': '#ffffff'}})

    r.check('the export dialog opens', open_dialog(r), r.s.run(DIALOG))
    r.s.run(TAB, 'Timeline')
    shown = wait(lambda: 'Export timeline' in r.s.run(DIALOG) and r.s.run(LEFT_OUT), 10)
    r.check('Timeline turns the dialog to Export timeline for Premiere Pro, remembered from nothing',
            shown and r.s.run(PRESSED) == ['Timeline', 'Premiere Pro'], [r.s.run(PRESSED), r.s.run(DIALOG)])
    left = r.s.run(LEFT_OUT)
    r.check('before anything is written it lists what stays in Nuzky: the title and the colour of the B-roll',
            left == ['Colour adjustments and LUTs', 'Titles and texts'], left)
    dialog = r.s.run(DIALOG)
    r.check('it says the captions go beside it as .srt and the file links to the original media',
            'Saved beside it as Morning routine.srt' in dialog and 'links to the original media' in dialog, dialog)
    time.sleep(0.3)
    r.shot('timeline-premiere')

    # Final Cut Pro and Resolve, then OpenTimelineIO, which no editor but Nuzky reads volume from.
    r.s.run(TAB, 'Final Cut, Resolve')
    r.check('Final Cut, Resolve says FCPXML 1.10', wait(lambda: 'FCPXML 1.10' in r.s.run(DIALOG), 5), r.s.run(DIALOG))
    r.s.run(TAB, 'OpenTimelineIO')
    otio_left = wait(lambda: (l := r.s.run(LEFT_OUT)) and 'Volume and sound fades 2×' in l and l, 5)
    r.check('OpenTimelineIO adds that other editors do not read volume and fades from it', otio_left, r.s.run(LEFT_OUT))
    r.shot('timeline-otio')

    # Premiere Pro XML, saved where the user chose, with the captions beside it.
    r.s.run(TAB, 'Premiere Pro')
    xml = folder / 'Morning routine.xml'
    save(r, 'Export…', to=xml)
    saved = wait(lambda: 'Saved to' in r.s.run(DIALOG), 10)
    files = sorted(p.name for p in folder.iterdir())
    r.check('Export… writes the XML and the captions beside it', saved and files == ['Morning routine.srt', 'Morning routine.xml'], files)
    r.check('the dialog says where, with the captions, Show in folder and Done',
            f'Saved to {xml}' in r.s.run(DIALOG) and 'Captions saved beside it: Morning routine.srt' in r.s.run(DIALOG)
            and r.s.run(BUTTON, 'Show in folder') and r.s.run(BUTTON, 'Done'), r.s.run(DIALOG))
    r.shot('timeline-saved')
    paths = [e.text for e in ET.parse(xml).getroot().iter('pathurl')] if xml.exists() else []
    r.check('the XML names the original files', {Path(p).name for p in paths} == {'talk.mp4', 'wide.mp4', 'music.mp3'}, paths)
    srt = (folder / 'Morning routine.srt').read_text() if (folder / 'Morning routine.srt').exists() else ''
    r.check('the .srt holds the captions', 'Good morning' in srt and 'here we go' in srt, srt)
    close_dialog(r)

    # The same file again: the save panel agreed to replace the XML, but the captions beside it are asked about.
    open_dialog(r)
    r.s.run(TAB, 'Timeline')
    r.check('the dialog opens on Timeline and Premiere Pro again', wait(lambda: r.s.run(PRESSED) == ['Timeline', 'Premiere Pro'], 5),
            r.s.run(PRESSED))
    wait(lambda: r.s.run(LEFT_OUT), 5)
    save(r, 'Export…', to=xml)
    asked = wait(lambda: 'Morning routine.srt already exists. Replace it?' in r.s.run(DIALOG), 10)
    r.check('it asks before replacing the captions file the save panel did not ask about', asked, r.s.run(DIALOG))
    r.shot('timeline-replace')
    r.s.run(CLICK, 'Replace')
    r.check('Replace writes both again', wait(lambda: 'Saved to' in r.s.run(DIALOG), 10), r.s.run(DIALOG))
    close_dialog(r)

    # Final Cut Pro XML and OpenTimelineIO into the same folder.
    for tab, name in [('Final Cut, Resolve', 'Morning routine.fcpxml'), ('OpenTimelineIO', 'Morning routine.otio')]:
        open_dialog(r)
        r.s.run(TAB, 'Timeline')
        wait(lambda: r.s.run(LEFT_OUT), 5)
        r.s.run(TAB, tab)
        time.sleep(0.3)
        save(r, 'Export…', to=folder / name)
        asked = wait(lambda: 'already exists' in r.s.run(DIALOG) or 'Saved to' in r.s.run(DIALOG), 10)
        if asked and 'already exists' in r.s.run(DIALOG):
            r.s.run(CLICK, 'Replace')
        r.check(f'{tab} writes {name}', wait(lambda: 'Saved to' in r.s.run(DIALOG), 10) and (folder / name).exists(), r.s.run(DIALOG))
        close_dialog(r)
    r.check('nothing went wrong on the way', not r.errors(), r.errors())
