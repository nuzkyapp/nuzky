"""Pictures and videos the user attaches to an AI panel message, with + or by pasting, as each agent gets them."""
import json, wave
from pathlib import Path


from e2e.ai_panel import CHIPS, agent, click, idle, new_chat, panel, runs, send, setup
from e2e.harness import FIXTURES, flow, wait
from e2e.relink import ANSWER_FILE_DIALOG

# A picture of `w` × `h` pasted into the field as a screenshot is: a file on the clipboard, without a path.
PASTE = """const [w, h, name] = arguments;
const c = document.createElement('canvas'); c.width = w; c.height = h;
const g = c.getContext('2d'); g.fillStyle = '#d02020'; g.fillRect(0, 0, w / 2, h); g.fillStyle = '#2040d0'; g.fillRect(w / 2, 0, w / 2, h);
const blob = await new Promise((done) => c.toBlob(done, 'image/png'));
const data = new DataTransfer(); data.items.add(new File([blob], name, {type: 'image/png'}));
const t = document.querySelector('aside[aria-label=AI] textarea'); t.focus();
return t.dispatchEvent(new ClipboardEvent('paste', {clipboardData: data, bubbles: true, cancelable: true}));"""
SENT = "return [...document.querySelectorAll('aside[aria-label=AI] [aria-label=Attached] button')].map((e) => e.getAttribute('aria-label'))"
PREVIEWS = "return document.querySelectorAll('aside[aria-label=AI] [aria-label=Attachments] img[src^=\"data:image/png\"]').length"
LOOK = """const l = document.querySelector('[data-testid=attachment-look]'), i = l?.querySelector('img');
return l && {name: l.getAttribute('aria-label'), own: i?.src.startsWith('data:image/jpeg') && [i.naturalWidth, i.naturalHeight], focused: l === document.activeElement}"""
TOASTS = "return window.__nuzky.store.getState().toasts.map((t) => t.text)"


def paste(r, w, h, name):
    return r.s.call(f'(async () => {{ {PASTE} }})()', w, h, name)


def drag(r, event, paths, where):
    """Files dragged from the desktop, at the middle of `where`."""
    return r.s.call("""(() => { const b = document.querySelector(arguments[2]).getBoundingClientRect(), d = navigator.userAgent.includes("Windows") ? window.devicePixelRatio : 1;
        return window.__TAURI_INTERNALS__.invoke('plugin:event|emit', {event: `tauri://drag-${arguments[0]}`,
          payload: {paths: arguments[1], position: {x: (b.left + b.width / 2) * d, y: (b.top + b.height / 2) * d}}}); })()""",
                    event, [str(p) for p in paths], where)


def open_panel(r):
    r.s.run('document.body.focus()')
    r.key('j', ctrlKey=True)
    wait(lambda: panel(r), 5)


@flow('ai_attachments', 'Pictures and videos go with an AI panel message: + picks files, Cmd+V pastes a screenshot and files drop on the chat, '
      'small pictures show them with × and larger on a click, Claude gets each picture turned the way Nuzky shows it and no larger than models take, '
      'a video as its path to import, also in a message sent while it works, and the chat keeps them', before=setup)
def ai_attachments(r):
    chat, timeline = 'aside[aria-label=AI]', 'section[aria-label=Timeline]'
    offer = "return document.querySelector('[data-testid=chat-drop]')?.innerText ?? null"
    from PIL import Image

    # Landscape pixels that EXIF turns upright, as a phone saves a portrait photo.
    photo = r.work / 'portrait-photo.jpg'
    exif = Image.Exif()
    exif[0x0112] = 6
    Image.new('RGB', (400, 200), (200, 40, 40)).save(photo, exif=exif.tobytes())
    sound = r.work / 'beep.wav'
    with wave.open(str(sound), 'wb') as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(48000)
        w.writeframes(b'\0\0' * 4800)
    video = FIXTURES / 'talk.mp4'
    open_panel(r)

    r.s.run(ANSWER_FILE_DIALOG, [str(photo), str(video), str(sound)])
    r.check('+ attaches the picture and the video picked, each as a small picture',
            click(r, 'Attach pictures or videos. You can also drop them on the chat or paste them.') == 'false'
            and wait(lambda: r.s.run(CHIPS)[:2] == ["Don't send portrait-photo.jpg", "Don't send talk.mp4"], 15)
            and wait(lambda: r.s.run(PREVIEWS) == 2, 5), [r.s.run(CHIPS), r.s.run(PREVIEWS)])
    r.check('a file with only sound is not attached and says why',
            wait(lambda: any('beep.wav has no picture' in t for t in r.s.run(TOASTS)), 5), r.s.run(TOASTS))

    pasted = paste(r, 3000, 1500, 'Screenshot.png')
    r.check('a pasted screenshot is attached too, without pasting any text',
            pasted.get('ok') and wait(lambda: r.s.run(CHIPS)[2:3] == ["Don't send Screenshot.png"], 15)
            and agent(r)['draft'] == '', [pasted, r.s.run(CHIPS), agent(r)])
    kept = sorted((r.work / 'data/nuzky/attachments').glob('*.png'))
    r.check("Nuzky keeps the pasted picture in its own data, as the clipboard has no file", len(kept) == 1, kept)
    paste(r, 64, 64, 'Extra.png')
    wait(lambda: "Don't send Extra.png" in r.s.run(CHIPS), 15)
    r.check('× takes an attachment off the message',
            click(r, "Don't send Extra.png") == 'false'
            and wait(lambda: r.s.run(CHIPS) == ["Don't send portrait-photo.jpg", "Don't send talk.mp4", "Don't send Screenshot.png",
                                                "Don't send the playhead"], 5), r.s.run(CHIPS))
    r.shot('attached')

    send(r, 'What is in what I attached?')
    idle(r)
    run = runs(r)[-1]
    r.check('Claude gets both pictures as JPEGs, the photo upright and the screenshot no wider than 1568 pixels',
            run['pictures'] == [[200, 400], [1568, 784]], run['pictures'])
    r.check('the message names each attachment, the video by its path to import with import_media',
            f'[Nuzky] The user attached the video {video}. To see or use it, add it to the project with import_media.' in run['prompt']
            and f'[Nuzky] The user attached the picture {photo}; you see it with this message. To put it in the video or on a cover, add it to the project with import_media.' in run['prompt']
            and f"{Path('/nuzky/attachments', kept[0].name)}; you see it" in run['prompt'], run['prompt'])
    text = panel(r)['text']
    r.check("the agent's answer comes back", 'I see 2 pictures (200×400, 1568×784) and 1 videos.' in text, text)
    r.check('the sent message shows what went with it, and the field is empty of attachments again',
            r.s.run(SENT) == ['Picture portrait-photo.jpg', 'Video talk.mp4', 'Picture Screenshot.png']
            and r.s.run(CHIPS) == ["Don't send the playhead"], [r.s.run(SENT), r.s.run(CHIPS)])
    r.shot('sent')
    click(r, 'Picture Screenshot.png')
    r.check('a click on a sent picture shows it larger, from the file itself, and takes the keyboard',
            wait(lambda: r.s.run(LOOK) == {'name': 'Picture Screenshot.png', 'own': [1568, 784], 'focused': True}, 10), r.s.run(LOOK))
    r.shot('larger')
    r.key('ArrowLeft')
    r.check('← goes to the one before it', wait(lambda: (r.s.run(LOOK) or {}).get('name') == 'Video talk.mp4', 5), r.s.run(LOOK))
    r.s.run("window.__nuzky.store.setState({selection: [window.__nuzky.store.getState().snap.project.tracks.flatMap((t) => t.clips)[0].id]})")
    r.key('Delete')
    r.check('Delete there leaves the selected clip alone', len(r.track()) == 1 and r.s.run(LOOK) is not None, r.track())
    r.s.run('window.__nuzky.store.setState({selection: []})')
    r.key('Escape')
    r.check('Esc closes it and gives the keyboard back to the picture', wait(lambda: r.s.run(LOOK) is None, 5)
            and r.s.run("return document.activeElement?.getAttribute('aria-label')") == 'Picture Screenshot.png', r.s.run(LOOK))
    saved = wait(lambda: [json.loads(f.read_text()) for f in (r.work / 'data/nuzky/chats').glob('*/*.json')], 5)
    attached = [it.get('attachments') for it in saved[0]['items'] if it['kind'] == 'user'] if saved else None
    r.check('the saved chat keeps the attachments with their previews, so reopening it shows them',
            attached and [a['name'] for a in attached[0]] == ['portrait-photo.jpg', 'talk.mp4', 'Screenshot.png']
            and all(a['preview'].startswith('data:image/png;base64,') for a in attached[0]), attached)

    # A picture sent while Claude works reaches it in the same turn.
    send(r, 'steer me')
    wait(lambda: 'Pracuju' in panel(r)['text'] or 'Splitting' in panel(r)['text'] or len(r.track()) > 1, 15)
    paste(r, 800, 600, 'Steer.png')
    wait(lambda: "Don't send Steer.png" in r.s.run(CHIPS), 15)
    send(r, 'split here too')
    steered = r.work / 'fake/steered.jsonl'
    got = wait(lambda: steered.exists() and [json.loads(line) for line in steered.read_text().splitlines()], 15) or []
    r.check('a picture sent while Claude works goes with that message', [m['pictures'] for m in got] == [[[800, 600]]], got)
    idle(r)

    # Files dropped on the chat go with the message, and not into the project.
    new_chat(r)
    assets = len(r.state()['assets'])
    drag(r, 'enter', [photo, video, sound], timeline)
    r.check('files dragged over the timeline are not offered to the chat',
            wait(lambda: r.s.run('return !!window.__nuzky.store.getState().fileDrag'), 5) and r.s.run(offer) is None, r.s.run(offer))
    drag(r, 'over', [], chat)
    r.check('over the chat they are, without the sound, and the timeline lets go of them',
            wait(lambda: r.s.run(offer) == 'Attach 2 files to your message', 5)
            and r.s.run('return window.__nuzky.store.getState().fileDrag') is None, r.s.run(offer))
    r.shot('drag')
    drag(r, 'drop', [photo, video], chat)
    r.check('dropped there they are attached, the field is ready to type in and nothing is imported',
            wait(lambda: r.s.run(CHIPS)[:2] == ["Don't send portrait-photo.jpg", "Don't send talk.mp4"], 15) and r.s.run(offer) is None
            and r.s.run('return document.activeElement?.tagName') == 'TEXTAREA' and len(r.state()['assets']) == assets,
            [r.s.run(CHIPS), r.s.run(offer), len(r.state()['assets']), assets])
    drag(r, 'enter', [r.work / 'notes.pdf'], chat)
    r.check('a file the chat does not take says so before it is dropped',
            wait(lambda: r.s.run(offer) == 'The chat takes pictures and videos', 5), r.s.run(offer))
    r.shot('drag-refused')
    drag(r, 'leave', [], chat)
    wait(lambda: r.s.run(offer) is None, 5)

    for name in ('portrait-photo.jpg', 'talk.mp4'):
        click(r, f"Don't send {name}")

    # A draft's attachment stays with the chat it was added in, as its text does.
    send(r, 'Hello there')
    idle(r)
    paste(r, 64, 64, 'ForThisChat.png')
    wait(lambda: "Don't send ForThisChat.png" in r.s.run(CHIPS), 15)
    past = 'ul[aria-label="Past chats"]'
    click(r, 'Past chats in this project')
    wait(lambda: r.s.run(f"return !!document.querySelector('{past}')"), 5)
    click(r, 'What is in what I attached?', past)
    r.check('opening another chat leaves the attachment with the draft it was added to',
            wait(lambda: 'I see 2 pictures' in panel(r)['text'], 10) and "Don't send ForThisChat.png" not in r.s.run(CHIPS), r.s.run(CHIPS))
    click(r, 'Past chats in this project')
    wait(lambda: r.s.run(f"return !!document.querySelector('{past}')"), 5)
    click(r, 'Hello there', past)
    r.check('and going back brings it back', wait(lambda: "Don't send ForThisChat.png" in r.s.run(CHIPS), 10), r.s.run(CHIPS))
