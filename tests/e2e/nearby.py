"""The person's projects on their phone and their computer: the desktop app and the phone's own engine
(crates/mobile, driven by its `drive` example with a data folder of its own) sign in to one account on the real account
server, find each other on this machine's network address and copy projects with their media both ways."""
import hashlib, json, os, queue, subprocess, threading, time
from pathlib import Path

from e2e.account import EMAIL, browse, needs as server_needs, setup as account_setup
from e2e.harness import FIXTURES, ROOT, WINDOW, flow, wait
from e2e.home import resize
from e2e.style import answer

DRIVE = ROOT / 'target/debug/examples/drive'
PHONE = "Alex's iPhone"
DIALOG = "return document.querySelector('[aria-labelledby=share-title]')?.innerText ?? ''"
BAR = "return document.querySelector('header')?.innerText ?? ''"


def needs():
    return server_needs()


def setup(r):
    account_setup(r)
    r.code = r.work / 'phone-code.txt'
    r.env.update(NUZKY_TEST_PHONE_CODE=str(r.code))
    built = subprocess.run(['cargo', 'build', '--locked', '-p', 'nuzky-mobile', '--example', 'drive'], cwd=ROOT, capture_output=True, text=True)
    if built.returncode:
        raise RuntimeError(built.stderr[-2000:])


class Phone:
    """The phone app's engine without its screens."""

    def __init__(self, r, name=PHONE):
        self.r, self.name, self.data = r, name, r.work / name
        self.process, self.lines = None, None

    def start(self):
        whisper_libraries = max((ROOT / 'target/debug/build').glob('whisper-rs-sys-*/out/lib'), key=lambda p: p.stat().st_mtime, default='')
        env = {**os.environ, 'LD_LIBRARY_PATH': str(whisper_libraries), 'NUZKY_ACCOUNT_ISSUER': self.r.endpoints['url'], 'NUZKY_TEST_PHONE': self.name,
               'NUZKY_TEST_ACCOUNT_KEYCHAIN': str(self.r.work / f'{self.name}-keychain.json')}
        log = (self.r.work / f'{self.name}.log').open('a')
        self.process = subprocess.Popen([str(DRIVE), str(self.data / 'data'), str(self.data / 'cache')], env=env, text=True,
                                        stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=log)
        lines = self.lines = queue.Queue()
        threading.Thread(target=lambda out=self.process.stdout: [lines.put(line) for line in out], daemon=True).start()
        self.lines.get(timeout=60)

    def stop(self):
        if self.process and self.process.poll() is None:
            self.process.kill()
            self.process.wait()

    def call(self, method, args=None, timeout=60):
        self.process.stdin.write(f'{method} {json.dumps(args or {})}\n')
        self.process.stdin.flush()
        while True:
            line = self.lines.get(timeout=timeout)
            if line.startswith(method + ' '):
                answer = json.loads(line[len(method) + 1:])
                if answer.get('error'):
                    raise RuntimeError(f'{method}: {answer["error"]}')
                return answer.get('result', answer.get('ok'))

    def status(self):
        return self.call('nearbyStatus')

    def projects(self):
        return {p['name']: p for p in self.call('projects')['projects']}

    def rename(self, name):
        self.call('edit', {'cmds': [{'type': 'renameProject', 'name': name}]})


def sha(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def library(r):
    return {p['name']: p for p in answer(r, 'window.__nuzky.api.library()')['projects']}


def snap(r):
    return r.s.run('const s = window.__nuzky.store.getState().snap; return {name: s.project.name, elsewhere: s.elsewhere, readOnly: s.readOnly, path: s.path}')


def rename(r, name):
    return r.s.call('window.__nuzky.store.getState().edit(arguments[0])', {'type': 'renameProject', 'name': name})


@flow('nearby', "A phone signs in with the computer's code and the projects copy between them with their videos, an edit "
      'moves from one to the other and back, a project changed on both asks which one stays, and a deleted one goes '
      'from both', before=setup, needs=needs)
def nearby(r):
    phone = Phone(r)
    try:
        resize(r, *WINDOW)
        r.import_media(FIXTURES / 'talk.mp4')
        r.add_clip('talk.mp4')
        r.check('the computer has a project with a video', rename(r, 'Morning run')['ok'] and wait(lambda: snap(r)['name'] == 'Morning run'))

        r.s.run("window.__nuzky.remote.setState({dialog: true, link: false})")
        r.check('signed out, Your phone offers to sign in', wait(lambda: 'Continue with Google' in r.s.run(DIALOG), 10), r.s.run(DIALOG))
        time.sleep(0.6)
        r.shot('your-phone-signed-out')
        browse(r, 'email')
        r.s.run("[...document.querySelectorAll('[aria-labelledby=share-title] button')].find((b) => b.textContent.trim() === 'Continue with email').click()")
        r.check('signed in, it shows a code', wait(lambda: EMAIL in r.s.run(DIALOG) and r.code.exists(), 25), r.s.run(DIALOG))
        time.sleep(0.6)
        r.shot('your-phone')

        phone.start()
        code = r.code.read_text()
        offer = phone.call('accountReadCode', {'code': code})
        r.check('the phone reads whose account the code is', offer['email'] == EMAIL and offer['computer'], offer)
        began = time.time()
        status = phone.call('accountSignInWithCode', {'code': code})
        r.check('and signs in with it, without a password', status['state'] == 'signedIn' and status['email'] == EMAIL, status)
        try:
            phone.call('accountReadCode', {'code': code})
            again = True
        except RuntimeError:
            again = False
        r.check('the code works once', not again)
        r.check('the computer sees the phone', wait(lambda: f'{PHONE} is connected' in r.s.run(DIALOG), 40), [r.s.run(DIALOG), phone.status()])
        r.shot('connected')
        r.s.run("window.__nuzky.remote.setState({dialog: false})")

        r.check("the computer's project arrives on the phone", wait(lambda: 'Morning run' in phone.projects(), 40, 0.5), phone.status())
        print(f'   from the code to the project on the phone: {time.time() - began:.1f} s')
        videos = list((phone.data / 'data/media').glob('*/talk.mp4'))
        r.check('with its video, whole', len(videos) == 1 and sha(videos[0]) == sha(FIXTURES / 'talk.mp4'), videos)
        r.check('and nothing half copied is left', not list((phone.data / 'data/nearby').glob('*.part')))

        phone.call('create', {'media': [str(FIXTURES / 'phone_hevc_vfr.mov')], 'format': 'original'})
        phone.rename('Powder day')
        r.check("a project made on the phone arrives on the computer", wait(lambda: 'Powder day' in library(r), 40, 0.5), phone.status())
        r.check('it says where it was changed', wait(lambda: PHONE in (r.s.run('return window.__nuzky.nearby.getState().status') or {}).get('changedOn', {}).values(), 10))
        r.s.run("window.__nuzky.store.setState({view: 'home'})")
        wait(lambda: f'Edited on {PHONE}' in r.s.run('return document.body.innerText'), 10)
        time.sleep(1)
        r.shot('home')
        r.check('the card says so too', f'Edited on {PHONE}' in r.s.run('return document.body.innerText'))
        r.s.run("window.__nuzky.store.setState({view: 'editor'})")

        # The phone takes the open project over.
        path = phone.projects()['Morning run']['path']
        phone.call('nearbyOpening', {'path': path})
        phone.call('open', {'path': path})
        r.check('opened on the phone, the computer only shows the project', wait(lambda: snap(r)['elsewhere'] == PHONE, 10) and snap(r)['readOnly'], snap(r))
        phone.rename('Morning run, phone')
        r.check("the phone's edit shows on the computer at once", wait(lambda: snap(r)['name'] == 'Morning run, phone', 10), snap(r))
        r.check('the bar says where it is edited', wait(lambda: f'Editing on {PHONE}' in r.s.run(BAR), 5), r.s.run(BAR))
        r.s.run("const s = window.__nuzky.store; s.setState({selection: [s.getState().snap.project.tracks.find((t) => t.id === 'main').clips[0].id]})")
        r.check('and the clip settings are locked', wait(lambda: r.s.run("return !!document.querySelector('[data-dock-slot=inspector] [data-ai-dim]')"), 5))
        time.sleep(0.5)
        r.shot('editing-on-phone')
        rename(r, 'Refused')
        time.sleep(1)
        r.check('the computer refuses edits meanwhile', snap(r)['name'] == 'Morning run, phone', snap(r))

        phone.rename('Last on the phone')
        r.s.run("[...document.querySelectorAll('header button')].find((b) => b.textContent.trim() === 'Edit here').click()")
        r.check('Edit here takes it back with the last edit of the phone', wait(lambda: not snap(r)['readOnly'], 10)
                and snap(r)['name'] == 'Last on the phone', snap(r))
        r.check('and the phone only shows it now', wait(lambda: phone.call('snapshot').get('elsewhere'), 10), phone.call('snapshot').get('elsewhere'))
        rename(r, 'Morning run')
        r.check("the computer's edit reaches the phone", wait(lambda: phone.call('snapshot')['project']['name'] == 'Morning run', 15), phone.call('snapshot')['project']['name'])
        phone.call('close', {'wait': True})
        phone.call('nearbyClosed')

        # Both change it while apart.
        phone.stop()
        rename(r, 'Cut on the computer')
        issuer, r.endpoints['url'] = r.endpoints['url'], 'http://127.0.0.1:9'
        phone.start()
        r.endpoints['url'] = issuer
        phone.call('open', {'path': path})
        phone.rename('Cut on the phone')
        phone.call('close', {'wait': True})
        phone.stop()
        phone.start()
        clash = wait(lambda: phone.status()['clashes'], 40, 0.5)
        r.check('a project changed on both asks which one stays', clash and clash[0]['name'] == 'Cut on the phone', phone.status())
        time.sleep(2)
        r.check('and neither is touched before the answer', snap(r)['name'] == 'Cut on the computer' and 'Cut on the phone' in phone.projects(), [snap(r), list(phone.projects())])
        phone.call('nearbyChoose', {'id': clash[0]['id'], 'mine': True})
        r.check("the phone's version goes to the computer", wait(lambda: snap(r)['name'] == 'Cut on the phone', 20), snap(r))
        labels = [v['label'] for v in answer(r, 'window.__nuzky.api.listVersions(20)')]
        r.check("and the computer's stays in its versions", f'From {PHONE}' in labels and len(labels) > 1, labels[:4])

        phone.call('trashProjects', {'paths': [phone.projects()['Powder day']['path']]})
        r.check('a project deleted on the phone goes from the computer too', wait(lambda: 'Powder day' not in library(r), 20, 0.5), list(library(r)))
        phone.call('create', {'media': [str(FIXTURES / 'talk.mp4')], 'format': 'original'})
        phone.rename('Second try')
        phone.call('close', {'wait': True})
        phone.call('nearbyClosed')
        r.check('another project from the phone arrives', wait(lambda: 'Second try' in library(r), 40, 0.5), phone.status())
        gone = library(r)['Second try']['path']
        r.check('deleted on the computer', r.s.call('window.__nuzky.api.trashProjects(arguments[0])', [gone])['ok'])
        r.check('it goes from the phone and does not come back', wait(lambda: 'Second try' not in phone.projects(), 20, 0.5)
                and not wait(lambda: 'Second try' in phone.projects() or 'Second try' in library(r), 5, 0.5), list(phone.projects()))
        r.check('Undo brings it back on both', r.s.call('window.__nuzky.api.restoreProjects(arguments[0])', [gone])['ok']
                and wait(lambda: 'Second try' in phone.projects() and 'Second try' in library(r), 30, 0.5), [list(phone.projects()), list(library(r))])
        r.check('and the other one stays on both', 'Cut on the phone' in library(r) and 'Cut on the phone' in phone.projects())

        phone.call('accountSignOut')
        r.check('signed out, the phone is gone from the computer', wait(lambda: not any(d['here'] for d in r.s.run('return window.__nuzky.nearby.getState().status.devices')), 30))
    finally:
        phone.stop()
        if r.server.poll() is None:
            r.server.terminate()
            r.server.wait(timeout=10)
