"""New sounds in the Audio tab from ChatGPT or ElevenLabs, against a local server in ElevenLabs' place. A key it does not know
stays in the field with the reason and is not kept; a good one connects where the sound is described, whose words stay.
The sound says what it costs, can be stopped, and once made shows first, plays and goes on the timeline. Out of credits, the
form says so. An agent is told to ask who makes the sound while both can, and asks again before a dear one."""
import base64, json, math, re, struct, subprocess, threading, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

from e2e.harness import FIXTURES, Bridge, flow, wait
from e2e.layout import resize
from e2e.read_aloud import choose_language

GOOD, BAD = 'sk_0123456789abcdef0123456789abcdef4f2a', 'sk_ffffffffffffffffffffffffffffffff9c1e'
LANGUAGES = [('ar', 'Arabic'), ('cs', 'Czech'), ('en', 'English'), ('fr', 'French'), ('de', 'German'), ('ja', 'Japanese'), ('es', 'Spanish')]
WORDS = 'An old wooden door creaks open'
MAKER = "[data-make-sound=effect]"
TYPE = """const f = document.querySelector(arguments[0]); f.focus();
Object.getOwnPropertyDescriptor(Object.getPrototypeOf(f), 'value').set.call(f, arguments[1]);
f.dispatchEvent(new Event('input', {bubbles: true}))"""
PRESS = """const b = [...document.querySelectorAll(arguments[0] + ' button')].find((b) => b.textContent.trim().startsWith(arguments[1]));
if (!b || b.getAttribute('aria-disabled') === 'true') return false; b.focus(); b.click(); return true"""


def voice(id, name, category, gender, language='en'):
    return {'voice_id': id, 'name': name, 'category': category, 'is_owner': category == 'cloned',
            'labels': {'gender': gender, 'descriptive': 'calm', 'language': language}, 'preview_url': None}


def speech(text):
    """A tone for every letter, a twelfth of a second long, with the times ElevenLabs gives them."""
    step = 1 / 12
    samples = [int(9000 * math.sin(i / 9)) if text[min(int(i / 24_000 / step), len(text) - 1)] != ' ' else 0 for i in range(int(len(text) * step * 24_000))]
    return {'audio_base64': base64.b64encode(struct.pack(f'<{len(samples)}h', *samples)).decode(),
            'alignment': {'characters': list(text), 'character_start_times_seconds': [i * step for i in range(len(text))],
                          'character_end_times_seconds': [(i + 1) * step for i in range(len(text))]}}


def scribed(sound, phrases):
    """What ElevenLabs answers about `sound`: the phrases on its stretches of speech, their words sharing the time of each."""
    told = subprocess.run(['ffmpeg', '-v', 'info', '-i', str(sound), '-af', 'silencedetect=noise=-35dB:d=0.6', '-f', 'null', '-'], capture_output=True, text=True).stderr
    edges = [0.0, *(float(t) for t in re.findall(r'silence_(?:start|end): ([\d.]+)', told))]
    words = []
    for phrase, start, end in zip(phrases, edges[0::2], edges[1::2]):
        parts = phrase.split()
        step = (end - start) / sum(len(part) + 1 for part in parts)
        for part in parts:
            words += [{'text': part, 'type': 'word', 'start': start, 'end': start + len(part) * step, 'logprob': -0.05},
                      {'text': ' ', 'type': 'spacing', 'start': start + len(part) * step, 'end': start + (len(part) + 1) * step, 'logprob': 0}]
            start += (len(part) + 1) * step
    return {'language_code': 'ces', 'language_probability': 0.99, 'text': ' '.join(phrases), 'words': words, 'transcription_id': 't1'}


class Labs:
    def __init__(self, work):
        door = work / 'door.mp3'
        subprocess.run(['ffmpeg', '-v', 'error', '-y', '-f', 'lavfi', '-i', 'sine=frequency=330:duration=5', '-c:a', 'libmp3lame', str(door)], check=True)
        self.sound, self.seen, self.slow, self.credits = door.read_bytes(), [], 0, True
        self.work, self.sent, self.leaked, self.dubbed_at = work, [], False, 0
        self.phrases, self.heard, self.refusal, self.wait, self.drop = [], [], None, threading.Event(), False
        self.wait.set()
        dub = work / 'dub.flac'
        subprocess.run(['ffmpeg', '-v', 'error', '-y', '-f', 'lavfi', '-i', 'sine=frequency=550:duration=14.3', '-c:a', 'flac', str(dub)], check=True)
        self.dub = dub.read_bytes()
        self.vtt = b'WEBVTT\n\n00:00:01.000 --> 00:00:03.000\nWe looked for this place all week.\n\n00:00:04.000 --> 00:00:06.000\nOur landlord showed it to us.\n'
        labs = self

        class Handler(BaseHTTPRequestHandler):
            def do_GET(self):
                labs.answer(self, None)

            def do_POST(self):
                labs.answer(self, self.rfile.read(int(self.headers.get('Content-Length', 0))))

            def do_HEAD(self):
                labs.answer(self, None)

            def log_message(self, *args):
                pass

        self.http = ThreadingHTTPServer(('127.0.0.1', 0), Handler)
        self.url = f'http://127.0.0.1:{self.http.server_port}'
        threading.Thread(target=self.http.serve_forever, daemon=True).start()

    def answer(self, request, body):
        path = request.path.split('?')[0]
        form = path in ('/v1/dubbing/project', '/v1/speech-to-text')
        self.seen.append((path, body if form else json.loads(body) if body else None))
        status, answer = 200, b''
        # The dub lies in storage, which must never see the key.
        if path.startswith('/files/'):
            self.leaked |= 'xi-api-key' in request.headers
            return self.send(request, 200, self.dub if path.endswith('flac') else self.vtt)
        # As the real one answered a key it does not know on 31 Dec 2026.
        if request.headers.get('xi-api-key') != GOOD:
            status, answer = 400, {'detail': {'code': 'invalid_api_key', 'message': 'API key is invalid.'}}
        elif path == '/v1/user/subscription':
            answer = {'tier': 'creator', 'character_count': 58_800, 'character_limit': 100_000}
        elif path == '/v1/speech-to-text':
            if self.refusal:
                status, answer = self.refusal[0], {'detail': {'code': self.refusal[1], 'message': 'No.'}}
            else:
                given = self.work / f'heard-{len(self.heard)}.flac'
                given.write_bytes(body[body.index(b'fLaC'):body.rindex(b'\r\n--')])
                self.heard.append((given, body[:body.index(b'fLaC')].decode()))
                if self.drop:
                    return request.connection.close()
                self.wait.wait(60)
                answer = scribed(given, self.phrases)
        elif form:
            given = self.work / 'sent.flac'
            given.write_bytes(body[body.index(b'fLaC'):body.rindex(b'\r\n--')])
            self.sent.append((given, b'name="target_language"\r\n\r\nen\r\n' in body))
            answer = {'project_id': 'p1', 'status': 'queued'}
        elif path == '/v1/dubbing/project/p1':
            answer = {'project_id': 'p1', 'status': 'ready', 'language_ids': ['l1']}
        elif path == '/v1/dubbing/project/p1/language/l1':
            answer = {'status': 'processing'} if time.time() < self.dubbed_at else {'status': 'completed', 'outputs': {
                'lossless_audio': f'{self.url}/files/dub.flac', 'subtitles': f'{self.url}/files/dub.vtt'}}
        elif path == '/v2/voices':
            answer = {'voices': [voice('Zuzana1', 'Zuzana', 'professional', 'female', 'sk'), voice('Adela1', 'Adela', 'professional', 'female', 'cs'), voice('Clone1', 'My clone', 'cloned', 'male')], 'has_more': False}
        elif path == '/v1/models':
            answer = [{'model_id': 'eleven_v3', 'can_do_text_to_speech': True, 'maximum_text_length_per_request': 5000,
                       'languages': [{'language_id': code, 'name': name} for code, name in LANGUAGES]}]
        elif path.startswith('/v1/text-to-speech/'):
            answer = speech(json.loads(body)['text'])
        elif path in ('/v1/sound-generation', '/v1/music'):
            time.sleep(self.slow)
            answer = self.sound
            if not self.credits:
                status, answer = 402, {'detail': {'code': 'insufficient_credits', 'message': 'Out of credits.'}}
        else:
            status, answer = 404, {'detail': {'code': 'not_found', 'message': path}}
        self.send(request, status, answer if isinstance(answer, bytes) else json.dumps(answer).encode())

    def send(self, request, status, answer):
        try:
            request.send_response(status)
            request.send_header('Content-Length', str(len(answer)))
            request.end_headers()
            request.wfile.write(answer)
        except BrokenPipeError:
            pass

    def made(self):
        return [body for path, body in self.seen if path == '/v1/sound-generation']


def setup(r):
    r.labs = Labs(r.work)
    fake = FIXTURES.parent / 'tests/e2e'
    r.env.update(NUZKY_ELEVENLABS_API=r.labs.url, NUZKY_TEST_KEYCHAIN=str(r.work / 'keychain'), NUZKY_AGENT_CODEX=str(fake / 'fake_codex'),
                 NUZKY_AGENT_CLAUDE=str(fake / 'fake_agent'), NUZKY_FAKE_AGENT_LOG=str(r.work / 'fake'))


def refused_with(bridge, tool, arguments):
    try:
        return f'not refused: {bridge.call(tool, arguments)}'
    except RuntimeError as error:
        return str(error)


def text(r, selector=MAKER):
    return r.s.run('return document.querySelector(arguments[0])?.innerText ?? null', selector, retries=3)


@flow('elevenlabs', 'New sounds from ChatGPT or ElevenLabs in the Audio tab: a wrong key says so and is not kept, a good one connects in '
      'place, the price shows before, Stop ends the wait, the sound made leads the list and goes on the timeline, no credits says '
      'so, and an agent asks who makes the sound and before a dear one', before=setup)
def elevenlabs(r):
    labs = r.labs
    resize(r, 1440, 900)
    r.import_media(FIXTURES / 'talk.mp4')
    r.add_clip('talk.mp4')
    r.seek(1_000_000)
    for name in ('Audio', 'Sound effects'):
        r.s.run("[...document.querySelectorAll('[role=tab]')].find((t) => t.textContent.trim() === arguments[0]).click()", name)
    row = wait(lambda: (t := text(r)) and 'Make a new sound' in t and t, 5)
    r.check('a new sound is offered above the library', row, row)
    r.shot('closed')

    r.s.run(PRESS, MAKER, 'Make a new sound')
    r.s.run(TYPE, f'{MAKER} textarea', WORDS)
    r.check('ChatGPT makes it when only Codex is there', wait(lambda: 'Uses your ChatGPT plan' in text(r), 5), text(r))
    r.shot('chatgpt')
    r.s.run(PRESS, MAKER, 'ElevenLabs')
    wait(lambda: r.s.run("return !!document.querySelector('[data-elevenlabs-key]')"), 5)
    r.shot('connect')
    r.s.run(TYPE, '[data-elevenlabs-key]', BAD)
    r.s.run(PRESS, MAKER, 'Connect')
    refused = wait(lambda: "doesn't know this API key" in text(r) and text(r), 10)
    r.check('a key ElevenLabs does not know says so and stays in the field', refused and r.s.run("return document.querySelector('[data-elevenlabs-key]').value") == BAD, refused)
    r.check('and is not kept', not list(r.work.rglob('*elevenlabs*')))
    r.shot('refused')
    r.s.run(TYPE, '[data-elevenlabs-key]', GOOD)
    r.s.run(PRESS, MAKER, 'Connect')
    priced = wait(lambda: 'About 1¢' in text(r) and text(r), 10)
    r.check('a good key connects in place, with the words kept and the price shown', priced and r.s.run(f"return document.querySelector('{MAKER} textarea').value") == WORDS, priced)
    r.shot('ready')

    labs.slow = 20
    r.s.run(PRESS, MAKER, 'Make')
    r.check('Making shows with Stop', wait(lambda: 'Making' in text(r), 5), text(r))
    r.shot('making')
    r.s.run(PRESS, MAKER, 'Stop')
    r.check('Stop ends the wait at once', wait(lambda: 'About 1¢' in text(r), 3), text(r))
    labs.slow = 0
    r.s.run(PRESS, MAKER, 'Make')
    listed = wait(lambda: (l := text(r, 'section[aria-label="Made by AI"]')) and WORDS in l and l, 15)
    r.check('the sound made leads the ones made by AI and says who made it', listed and 'ElevenLabs' in listed, listed)
    asked = labs.made()[-1]
    r.check('ElevenLabs got the words, the length and the newest model', asked == {'text': WORDS, 'duration_seconds': 5.0, 'model_id': 'eleven_text_to_sound_v3'}, asked)
    r.shot('made')
    r.s.run("document.querySelector('[data-sound^=\"elevenlabs:\"] button[aria-label^=Add]').click()")
    added = wait(lambda: r.s.run("""return window.__nuzky.store.getState().snap.project.tracks.filter((t) => t.kind === 'audio')
        .flatMap((t) => t.clips.map((c) => [c.startUs, c.durationUs]))"""), 10)
    r.check('and goes on the timeline at the playhead', added and added[0][0] == 1_000_000 and abs(added[0][1] - 5_000_000) < 100_000, added)

    labs.credits = False
    r.s.run(PRESS, MAKER, 'Edit')
    wait(lambda: 'About 1¢' in text(r), 5)
    r.s.run(PRESS, MAKER, 'Make')
    r.check('without credits the form says so', wait(lambda: 'Not enough credits' in text(r), 10), text(r))
    r.shot('no-credits')
    labs.credits = True

    resize(r, 1024, 640)
    r.shot('small')
    resize(r, 1440, 900)
    r.s.run("window.__nuzky.settings.setState({open: true, pane: 'ai', target: 'elevenlabs'})")
    left = wait(lambda: (t := text(r, '[data-setting=elevenlabs]')) and '41,200' in t and t, 10)
    r.check('Settings shows the credits left', left, left)
    r.shot('settings')
    r.s.run("window.__nuzky.settings.setState({open: false})")

    r.wait_saved()
    bridge = Bridge(r, r.saved_project())
    sound = {'description': WORDS, 'kind': 'effect', 'seconds': 5}
    both = refused_with(bridge, 'generate_sound', sound)
    r.check('an agent has to ask who makes it while both can', 'WHICH_MAKER' in both, both)
    dear = refused_with(bridge, 'generate_sound', {'description': 'Calm piano', 'kind': 'music', 'seconds': 120, 'maker': 'elevenlabs'})
    r.check('and before a sound over a quarter', 'PRICE_UNCONFIRMED' in dear and '$0.30' in dear, dear)
    made = bridge.call('generate_sound', {**sound, 'maker': 'elevenlabs'})
    if job := made.get('job_id'):
        made = bridge.call('job', {'action': 'wait', 'job_id': job})
    r.check('and makes it once told who', 'elevenlabs:' in str(made), made)
    bridge.close()
    r.check('no error toast', not r.errors(), r.errors())


CZECH = 'Tohle místo jsme hledali celý týden. Nakonec nám ho ukázal pan domácí.'
VOICES = '[data-voiceover]'


@flow('elevenlabs-voice', 'A voice of the ElevenLabs account reads a Czech text: connected in the list of voices, the own voice first, the '
      'price before, Listen and then Add to timeline read it once, with captions on its words', before=setup)
def elevenlabs_voice(r):
    labs = r.labs
    resize(r, 1440, 900)
    r.import_media(FIXTURES / 'talk.mp4')
    r.add_clip('talk.mp4')
    r.seek(0)
    r.s.run("[...document.querySelectorAll('[role=tab]')].find((t) => t.textContent.trim() === 'Audio').click()")
    r.s.run("localStorage.setItem('nuzky.voiceoverMode', 'read'); [...document.querySelectorAll('[data-library-pane] header button')].find((b) => b.textContent.trim() === 'Voiceover').click()")
    wait(lambda: r.s.run("return !!document.querySelector('[data-voiceover]')"), 5)
    r.s.run("[...document.querySelectorAll('[data-voiceover] button')].find((b) => b.textContent.trim() === 'Read aloud').click()")
    wait(lambda: r.s.run("return !!document.querySelector('#read-aloud-voices')"), 10)
    choose_language(r, '#read-aloud-voices', 'Czech')
    wait(lambda: r.s.run(PRESS, VOICES, 'Connect ElevenLabs'), 10)
    wait(lambda: r.s.run("return !!document.querySelector('[data-elevenlabs-key]')"), 5)
    r.s.run(TYPE, '[data-elevenlabs-key]', GOOD)
    r.s.run(PRESS, VOICES, 'Connect')
    ids = wait(lambda: (v := r.s.run("return [...document.querySelectorAll('[data-pick-voice^=elevenlabs]')].map((b) => b.dataset.pickVoice)")) and v, 15)
    r.check('the voices of the account are listed, the own one first, then the Czech one', ids == ['elevenlabs-Clone1-cs', 'elevenlabs-Adela1-cs', 'elevenlabs-Zuzana1-cs'], ids)
    r.s.run("document.querySelector('#read-aloud-voices').parentElement.scrollIntoView()")
    r.shot('voices')
    r.s.run("document.querySelector('[data-pick-voice=elevenlabs-Clone1-cs]').click()")
    r.s.run(TYPE, '#voiceover-script', CZECH)
    r.s.run("document.querySelector('#voiceover-script').blur()")
    priced = wait(lambda: 'About 1¢, charged once' in text(r, VOICES) and text(r, VOICES), 5)
    r.check('the price shows before it is read', priced, text(r, VOICES))
    r.shot('voice-picked')
    r.s.run("document.querySelector('[data-listen]').click()")
    read = lambda: [body for path, body in labs.seen if path.startswith('/v1/text-to-speech/')]
    wait(lambda: read() and r.s.run("const p = window.__nuzky.sounds.getState().preview; return p && !p.loading"), 20)
    r.check('ElevenLabs reads the Czech text with the best model of the account', read() and read()[0]['text'] == CZECH and read()[0]['language_code'] == 'cs' and read()[0]['model_id'] == 'eleven_v3', read())
    r.s.run(PRESS, VOICES, 'Stop')
    r.s.run("[...document.querySelectorAll('[data-voiceover] label')].find((l) => l.textContent.includes('Add captions'))?.click()")
    wait(lambda: r.s.run("const b = document.querySelector('[data-add-speech]'); if (!b || b.getAttribute('aria-disabled') === 'true') return false; b.click(); return true"), 10)
    clips = wait(lambda: (c := r.s.run("""const p = window.__nuzky.store.getState().snap.project;
        const spoken = p.assets.find((a) => a.speech); const captions = p.tracks.find((t) => t.name === 'Captions');
        return spoken && captions && {voice: spoken.speech.voice, durationUs: spoken.durationUs, captions: captions.clips.map((c) => c.content.text).join(' ')}""")) and c, 30)
    r.check('it goes on the timeline with captions of its words', clips and clips['voice'] == 'elevenlabs-Clone1-cs' and 'pan domácí' in clips['captions'], clips)
    r.check('and what was listened to is not paid for again', len(read()) == 1, len(read()))
    r.shot('voice-added')
    r.s.run("window.__nuzky.store.getState().select([])")
    wait(lambda: r.s.run("const b = document.querySelector('[data-voices-toggle][aria-expanded=false]'); b?.click(); return !!b"), 5)
    wait(lambda: r.s.run("return !!document.querySelector('#read-aloud-voices [data-language]')"), 5)
    listed = r.s.run("""return [...document.querySelectorAll('#read-aloud-voices optgroup')].map((g) => [g.label, [...g.children].map((o) => o.textContent)])""")
    r.check('every language of the account is in the menu, the chosen one first', len(listed) == 2 and listed[0][1][0] == 'Czech'
            and sorted(name for _, names in listed for name in names) == sorted(name for _, name in LANGUAGES), listed)
    choose_language(r, '#read-aloud-voices', 'Spanish')
    r.check('the picked voice goes on in the language chosen', wait(lambda: r.s.run("return !!document.querySelector('[data-pick-voice=elevenlabs-Clone1-es][aria-pressed=true]')"), 5), text(r, VOICES))
    r.s.run("document.querySelector('#read-aloud-voices').parentElement.scrollIntoView()")
    r.shot('voice-spanish')
    r.s.run(TYPE, '#voiceover-script', 'La puerta se abre muy despacio.')
    wait(lambda: r.s.run("const b = document.querySelector('[data-listen]'); if (!b || b.getAttribute('aria-disabled') === 'true') return false; b.click(); return true"), 10)
    r.check('and reads in it', wait(lambda: len(read()) == 2 and read()[1]['language_code'] == 'es', 20), read())
    r.check('no error toast', not r.errors(), r.errors())


PROJECT = """const p = window.__nuzky.store.getState().snap; return {revision: p.revision, timelines: p.timelines.map((t) => [t.name, t.open]),
    tracks: p.project.tracks.map((t) => ({name: t.name, kind: t.kind, muted: !!t.muted, keep: !!t.keepInPlace,
        text: t.clips.map((c) => c.content.text ?? '').join(' ').trim(), clips: t.clips.map((c) => [c.startUs, c.durationUs])}))}"""


@flow('elevenlabs-dub', 'Dub into another language: the price and what is sent before anything is, only the speech goes out, never the '
      'music, Stop and dubbing again pays once, the English version comes as a timeline of its own with its captions, plays the dub '
      'in place of the original beside the same music, and one Undo removes it', before=setup)
def elevenlabs_dub(r):
    labs = r.labs
    resize(r, 1440, 900)
    r.import_media(FIXTURES / 'talk.mp4', FIXTURES / 'music.mp3')
    r.add_clip('talk.mp4')
    r.seek(0)
    r.s.run("""const s = window.__nuzky.store.getState(); const a = s.snap.project.assets.find((a) => a.name === 'music.mp3');
        s.edit({type: 'addClip', assetId: a.id, startUs: 0, trackId: null})""")
    wait(lambda: r.s.run("return window.__nuzky.store.getState().snap.project.tracks.some((t) => t.kind === 'audio')"), 10)
    caption = {'type': 'addCaptions', 'segments': [{'startUs': 1_000_000, 'endUs': 3_000_000, 'text': 'Tohle místo', 'words': []}],
               'style': {'fontSize': 60, 'color': '#ffffff'}}
    r.s.run('window.__nuzky.store.getState().edit(arguments[0])', caption)
    before = wait(lambda: (p := r.s.run(PROJECT)) and any(t['text'] for t in p['tracks']) and p, 10)
    r.s.run("[...document.querySelectorAll('[role=tab]')].find((t) => t.textContent.trim() === 'Audio').click()")
    wait(lambda: r.s.run(PRESS, '[data-library-pane] header', 'Dub'), 5)
    wait(lambda: r.s.run("return !!document.querySelector('dialog[open] [data-elevenlabs-key]')"), 10)
    r.s.run(TYPE, 'dialog[open] [data-elevenlabs-key]', GOOD)
    r.s.run(PRESS, 'dialog[open]', 'Connect')
    price = wait(lambda: text(r, '[data-dub-price]'), 10)
    r.check('the length and the price show before anything is sent', price and 'About 53¢' in price and not labs.sent, [price, len(labs.sent)])
    r.check('an own sound file is not sent unasked', r.s.run("const c = document.querySelector('dialog[open] input[type=checkbox]'); return c.closest('label').textContent.includes('music.mp3') && !c.checked"))
    r.check('and that the music stays', 'over the same music' in text(r, 'dialog[open]'), text(r, 'dialog[open]'))
    r.shot('dub-dialog')
    labs.dubbed_at = time.time() + 600
    r.s.run("document.querySelector('[data-dub-start]').click()")
    r.check('the speech is sent into English', wait(lambda: labs.sent, 40) and labs.sent[0][1], labs.sent)
    heard = subprocess.run(['ffmpeg', '-v', 'info', '-i', str(labs.sent[0][0]), '-af', 'volumedetect', '-f', 'null', '-'], capture_output=True, text=True).stderr
    r.check('as sound as long as the video', 'Duration: 00:00:14.3' in heard, heard[-400:])
    r.s.run("[...document.querySelectorAll('[role=tab]')].find((t) => t.textContent.trim() === 'Tools').click()")
    r.check('Tools shows it running', wait(lambda: 'Dubbing into English' in (text(r, '[data-tool=dub]') or ''), 15), text(r, '[data-tool=dub]'))
    r.shot('dub-running')
    r.s.run(PRESS, '[data-tool=dub]', 'Stop')
    r.check('Stop changes nothing and says what is charged', wait(lambda: 'without paying twice' in r.s.run("return document.body.innerText"), 10) and r.s.run(PROJECT) == before)
    labs.dubbed_at = time.time() + 600
    again = lambda: (wait(lambda: r.s.run(PRESS, '[data-tool=dub]', 'Choose'), 5),
                     wait(lambda: r.s.run("const b = document.querySelector('[data-dub-start]'); if (b.getAttribute('aria-disabled') === 'true') return false; b.click(); return true"), 10))
    again()
    wait(lambda: 'Dubbing into English' in (text(r, '[data-tool=dub]') or ''), 20)
    r.s.run("const s = window.__nuzky.store.getState(); s.edit({type: 'splitClip', clipId: s.snap.project.tracks[0].clips[0].id, atUs: 2_000_000})")
    wait(lambda: len(r.s.run(PROJECT)['tracks'][0]['clips']) == 2, 10)
    r.s.run("const s = window.__nuzky.store.getState(); s.edit({type: 'deleteClips', clipIds: [s.snap.project.tracks[0].clips[0].id]})")
    wait(lambda: len(r.s.run(PROJECT)['tracks'][0]['clips']) == 1, 10)
    labs.dubbed_at = 0
    r.check('a dub of speech that was cut meanwhile is not added, and it says how to get it',
            wait(lambda: 'not dubbed: The speech changed' in r.s.run("return document.body.innerText"), 30) and len(r.s.run(PROJECT)['timelines']) < 2, r.s.run("return document.body.innerText")[-600:])
    r.shot('dub-outdated')
    r.s.run("window.__nuzky.store.setState({toasts: []})")
    for _ in range(2):
        r.s.call('window.__nuzky.store.getState().undo()')
    r.check('after Undo the video is as it was', wait(lambda: r.s.run(PROJECT)['tracks'] == before['tracks'], 10), r.s.run(PROJECT))
    wait(lambda: r.s.run(PRESS, '[data-tool=dub]', 'Choose'), 5)
    wait(lambda: r.s.run("const b = document.querySelector('[data-dub-start]'); if (b.getAttribute('aria-disabled') === 'true') return false; b.click(); return true"), 10)
    ready = wait(lambda: 'English version ready' in r.s.run("return document.body.innerText"), 40)
    r.check('dubbing again gives the dub without sending it again', ready and len(labs.sent) == 1, len(labs.sent))
    now = r.s.run(PROJECT)
    r.check('beside the original, which stays open as it was', now['timelines'] == [['Timeline 1', True], ['English', False]] and now['tracks'] == before['tracks'], now['timelines'])
    r.shot('dub-ready')
    r.s.run("window.__nuzky.store.getState().toasts.find((t) => t.text === 'English version ready').action.run()")
    there = wait(lambda: (p := r.s.run(PROJECT)) and p['timelines'][1][1] and p, 10)
    sounds = [t for t in there['tracks'] if t['kind'] == 'audio']
    r.check('on it the original is silent, the dub follows the cut and the music plays on',
            there['tracks'][0]['muted'] and sorted((t['muted'], t['keep']) for t in sounds) == [(False, False), (False, True)], there['tracks'])
    said = ' '.join(t['text'] for t in there['tracks'] if t['name'] == 'Captions')
    r.check('and the captions are the words of the dub', 'We looked for this place' in said and 'Tohle' not in said, said)
    r.shot('dub-open')
    r.check('the key never went to the storage', not labs.leaked)
    r.s.call('window.__nuzky.store.getState().undo()')
    r.check('one Undo removes the version', wait(lambda: r.s.run(PROJECT)['tracks'] == before['tracks'] and len(r.s.run(PROJECT)['timelines']) < 2, 10), r.s.run(PROJECT)['timelines'])
    r.check('no error toast', not r.errors(), r.errors())


TAKE = [phrase for take, _, _, phrase in (line.split('\t') for line in (FIXTURES.parent / 'tests/e2e/reel_takes.tsv').read_text().splitlines()
                                          if line and not line.startswith('#')) if take == '1']
TAB = '[data-library-pane]'


def transcript_setup(r):
    setup(r)
    r.labs.phrases = TAKE
    r.env['NUZKY_TEST_SPEECH_CPU'] = '1'


def speech_jobs(r, kind='transcript'):
    return [j for j in r.state()['jobs'] if j['kind'] == kind]


@flow('elevenlabs-transcript', 'A computer weak in Polish offers ElevenLabs for the transcript: why, what it gets and the price before, '
      'nothing is sent until the user agrees, only the sound goes out and is paid once whatever happens, the words with their '
      'fillers are cut and captioned as always, and an agent asks before it spends', before=transcript_setup)
def elevenlabs_transcript(r):
    labs = r.labs
    resize(r, 1440, 900)
    r.import_media(FIXTURES / 'reel-1.mp4')
    r.add_clip('reel-1.mp4')
    wait(lambda: r.s.run("const s = [...document.querySelectorAll('[role=tab]')].find((t) => t.textContent.trim() === 'Transcript'); if (!s) return false; s.click(); return true"), 20)
    wait(lambda: r.s.run(f"return !!document.querySelector('{TAB} [data-transcribe]')"), 10)
    spoken = lambda language: r.s.run(f"""const s = document.querySelector('{TAB} select'); s.value = '{language}'; s.dispatchEvent(new Event('change', {{bubbles: true}}))""")
    spoken('pl')
    offer = wait(lambda: text(r, '[data-online-offer]'), 10)
    r.check('a computer weak in Polish says so and offers ElevenLabs', offer and 'of 100 Polish words wrong' in offer and 'Use ElevenLabs' in offer, offer)
    r.shot('transcript-offer')
    r.s.run(PRESS, '[data-online-offer]', 'Use ElevenLabs')
    wait(lambda: r.s.run("return !!document.querySelector('dialog[open] [data-elevenlabs-key]')"), 10)
    r.shot('transcript-connect')
    r.s.run(TYPE, 'dialog[open] [data-elevenlabs-key]', GOOD)
    r.s.run(PRESS, 'dialog[open]', 'Connect')
    wait(lambda: r.s.run("return !document.querySelector('dialog[open] [data-elevenlabs-key]')"), 10)
    said = text(r, 'dialog[open]')
    r.check('the dialog says what it gets, who pays and about how much', 'never the picture' in said and 'Your ElevenLabs account' in said and 'About 1¢' in said, said)
    r.shot('transcript-dialog')
    r.s.run(PRESS, 'dialog[open]', 'Cancel')
    r.check('Cancel leaves it to this computer', wait(lambda: text(r, '[data-online-offer]'), 5) and not labs.heard)
    r.s.run(PRESS, '[data-online-offer]', 'Use ElevenLabs')
    wait(lambda: r.s.run("const b = document.querySelector('dialog[open] [data-online-agree]'); if (!b || b.getAttribute('aria-disabled') === 'true') return false; b.click(); return true"), 10)
    price = wait(lambda: (t := text(r, f'{TAB} [data-online-price]')) and 'About 1¢' in t and t, 10)
    r.check('from then on the price stands by the button, and still nothing was sent', price and not labs.heard, price)
    r.shot('transcript-chosen')
    spoken('cs')
    wait(lambda: 'About 1¢' in (text(r, f'{TAB} [data-online-price]') or ''), 10)

    go = lambda: wait(lambda: r.s.run(f"const b = document.querySelector('{TAB} [data-transcribe]'); if (!b || b.getAttribute('aria-disabled') === 'true') return false; b.click(); return true"), 10)
    for refusal, words, button in [((403, 'insufficient_permissions'), 'may not transcribe', 'Open keys'), ((402, 'insufficient_credits'), 'too few credits left', 'Add credits'),
                                   ((400, 'invalid_api_key'), "doesn't know this API key", 'Open keys')]:
        labs.refusal = refusal
        go()
        alert = wait(lambda: (t := text(r, f'{TAB} [role=alert]')) and words in t and t, 20)
        r.check(f'refused with {refusal[1]}, it says so with a way on', alert and button in alert, alert or text(r, TAB))
        r.shot(f'transcript-{refusal[1]}')
        r.s.run("window.__nuzky.store.setState({toasts: []})")
    labs.refusal, labs.drop = None, True
    go()
    lost = wait(lambda: (t := text(r, f'{TAB} [role=alert]')) and 'its answer never came' in t and t, 20)
    r.check('a connection lost after the sound was sent says it may be charged', lost, text(r, TAB))
    r.shot('transcript-lost')
    r.s.run("window.__nuzky.store.setState({toasts: []})")
    labs.drop, before = False, len(labs.heard)

    labs.wait.clear()
    go()
    wait(lambda: len(labs.heard) == before + 1 and 'ElevenLabs transcribes, about 1¢' in text(r, TAB), 20)
    r.shot('transcript-running')
    r.s.run(PRESS, TAB, 'Cancel')
    r.check('Cancel ends the wait and says what is charged', wait(lambda: 'at no extra cost' in r.s.run("return document.body.innerText"), 10), text(r, TAB))
    r.shot('transcript-stopped')
    go()
    time.sleep(1)
    labs.wait.set()
    view = "window.__nuzky.api.transcriptView(3, null).then((v) => JSON.stringify({words: v.words.map((w) => w.text), fillers: v.fillers, retakes: v.retakes}))"
    read = lambda: json.loads(r.s.call(view)['value'])
    words = wait(lambda: (v := read())['words'] and v, 30)
    r.check('transcribing again brings the words without sending the sound again', words and len(labs.heard) == before + 1, [words, len(labs.heard)])
    r.check('every word is there, the filler and the repeated attempts too', words['words'] == ' '.join(TAKE).split() and words['fillers'] == 1 and words['retakes'] == 2, words)
    sound, form = labs.heard[-1]
    about = subprocess.run(['ffprobe', '-v', 'error', '-show_entries', 'stream=codec_type,sample_rate,channels:format=duration', '-of', 'csv=p=0', str(sound)], capture_output=True, text=True).stdout.split()
    source = float(subprocess.run(['ffprobe', '-v', 'error', '-show_entries', 'format=duration', '-of', 'csv=p=0', str(FIXTURES / 'reel-1.mp4')], capture_output=True, text=True).stdout)
    r.check('only the sound went out, without the name of the file', about[0] == 'audio,16000,1' and abs(float(about[1]) - source) < 0.1 and 'reel' not in form, [about, source])
    asked = dict(re.findall(r'name="(\w+)"\r\n\r\n(.*?)\r\n', form))
    r.check('in Czech, with the fillers and the time of every word', asked == {'model_id': 'scribe_v3', 'timestamps_granularity': 'word', 'no_verbatim': 'false',
            'tag_audio_events': 'false', 'diarize': 'false', 'language_code': 'cs'}, asked)
    r.shot('transcript-words')

    length = lambda: r.s.run("return window.__nuzky.store.getState().snap.project.tracks[0].clips.reduce((s, c) => s + c.durationUs, 0)")
    whole = length()
    wait(lambda: r.s.run("const b = document.querySelector('[data-remove-retakes]'); if (!b || b.getAttribute('aria-disabled') === 'true') return false; b.click(); return true"), 20)
    r.check('Remove retakes and pauses cuts them', wait(lambda: length() < whole - 3_000_000, 10), [whole, length()])
    left = ' '.join(read()['words'])
    r.check('and keeps the last attempt', left == 'Dneska vám ukážu, jak natočit video za deset minut. nejdřív potřebujete dobrý mikrofon.', left)
    r.shot('transcript-cut')
    r.s.run("[...document.querySelectorAll('[role=tab]')].find((t) => t.textContent.trim() === 'Captions').click()")
    wait(lambda: r.s.run("const b = document.querySelector('[data-generate-captions]'); if (!b) return false; b.click(); return true"), 10)
    captions = wait(lambda: r.s.run("return window.__nuzky.store.getState().snap.project.tracks.filter((t) => t.kind === 'text').flatMap((t) => t.clips.map((c) => c.content.text)).join(' ')"), 30)
    r.check('captions are made of the same words for nothing', captions and 'natočit' in captions and len(labs.heard) == before + 1, captions)
    time.sleep(0.5)
    r.shot('transcript-captions')

    r.import_media(FIXTURES / 'reel-2.mp4')
    r.add_clip('reel-2.mp4')
    r.wait_saved()
    bridge = Bridge(r, r.saved_project())
    unasked = refused_with(bridge, 'transcribe', {})
    r.check('an agent has to ask before it spends, also once the user chose ElevenLabs', 'PRICE_UNCONFIRMED' in unasked and len(labs.heard) == before + 1, unasked)
    made = bridge.call('transcribe', {'price_agreed': True})
    made = bridge.call('job', {'action': 'wait', 'job_id': made['job_id']})
    r.check('and sends only the new file once they agreed', made['status'] == 'done' and len(labs.heard) == before + 2, made)
    bridge.close()
    r.s.call("window.__nuzky.api.elevenLabsDisconnect()")
    off = json.loads(r.s.call("window.__nuzky.api.onlineSpeech('small', 'cs', null).then((s) => JSON.stringify(s))")['value'])
    r.check('disconnecting the account takes the agreement back', not off['on'] and not off['agreed'] and not off['connected'], off)
