"""Teams on the home screen, against the real account server in its test mode with two people. Alex makes a team with their
own rule, invites Marta and shares a logo; Marta, on the same computer after Alex signs out, finds it in Team home, starts a
video from the team's template and accepts what the AI suggests for the team's style; Alex sees who changed what, removes
Marta, and Marta's video stays with them as a personal one."""
import http.cookiejar, json, re, subprocess, time, urllib.error, urllib.parse, urllib.request
from pathlib import Path

from e2e import account
from e2e.account_sync import OtherComputer
from e2e.harness import Bridge, flow, wait
from e2e.home import resize
from e2e.relink import ANSWER_FILE_DIALOG

ALEX, MARTA = 'alex@alpine.example.test', 'marta@alpine.example.test'
CLICK = """const [scope, text, exact] = arguments;
const names = (b) => [b.getAttribute('aria-label'), b.innerText.trim()].filter(Boolean);
const all = [...document.querySelectorAll(scope)].flatMap((s) => [...s.querySelectorAll('button, [role=menuitem], [role=menuitemradio], [role=tab], [data-item]')]);
const fits = (n) => exact ? n === text : n.startsWith(text);
const b = all.find((b) => names(b).some(fits) && b.offsetParent !== null && b.getAttribute('aria-disabled') !== 'true') ;
if (!b) return false; b.focus(); b.click(); return true;"""
TYPE = """const el = document.querySelector(arguments[0]); if (!el) return false; el.focus();
const proto = el instanceof HTMLTextAreaElement ? HTMLTextAreaElement : HTMLInputElement;
Object.getOwnPropertyDescriptor(proto.prototype, 'value').set.call(el, arguments[1]);
el.dispatchEvent(new Event('input', {bubbles: true})); return true;"""
MAIN = 'main[aria-label="Team home"]'


class Person(OtherComputer):
    """Somebody at another computer: signed in to the app's side of the account and in a browser."""

    def __init__(self, server, mail, email):
        self.email, self.mail = email, mail
        with_email(email, lambda: super(Person, self).__init__(server, mail))
        self.jar = http.cookiejar.CookieJar()
        self.browser = urllib.request.build_opener(urllib.request.HTTPCookieProcessor(self.jar))

    def ask(self, method, path, body=None):
        return self.request(method, f'/api/auth{path}', body, {'Authorization': f'Bearer {self.token}'})

    def post(self, path, body):
        request = urllib.request.Request(self.server + path, json.dumps(body).encode(), method='POST',
                                         headers={'Content-Type': 'application/json', 'Accept': 'application/json', 'Origin': self.server})
        try:
            with self.browser.open(request, timeout=10) as response:
                return json.loads(response.read() or b'{}')
        except urllib.error.HTTPError as error:
            return {'status': error.code, **json.loads(error.read() or b'{}')}

    def accept(self):
        """Opens the newest invitation in the browser, signed in there, and accepts it."""
        self.post('/api/auth/email-otp/send-verification-otp', {'email': self.email, 'type': 'sign-in'})
        self.post('/api/auth/sign-in/email-otp', {'email': self.email, 'otp': mailed(self.mail, self.email, lambda m: m.get('code'))})
        link = mailed(self.mail, self.email, lambda m: re.search(r'https?://\S+/invite/open\?token=[\w-]+', json.dumps(m)))
        page = self.browser.open(link.group(0), timeout=10).read().decode()
        for invite in dict.fromkeys(re.findall(r'[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}', page)):
            answer = self.post('/api/account/teams/accept', {'invite': invite})
            if 'team' in answer:
                return answer['team']
        raise RuntimeError(f'the invitation was not accepted: {page[:400]}')


def with_email(email, run):
    import e2e.account_sync as sync
    before, sync.EMAIL = sync.EMAIL, email
    try:
        return run()
    finally:
        sync.EMAIL = before


def mailed(folder, to, pick):
    def look():
        for path in sorted(Path(folder).glob('*.json'), key=lambda p: p.stat().st_mtime, reverse=True):
            message = json.loads(path.read_text())
            if message['to'] == to and (found := pick(message)):
                return found
    return wait(look, 10) or RuntimeError(f'nothing was mailed to {to}')


def click(r, text, scope='body', exact=False):
    if not wait(lambda: r.s.run(CLICK, scope, text, exact), 10):
        raise RuntimeError(f'{text} is not there to click in {scope}: ' + (r.s.run('return document.querySelector(arguments[0])?.innerText', scope) or '')[:600])


def fill(r, selector, text):
    if not wait(lambda: r.s.run(TYPE, selector, text), 10):
        raise RuntimeError(f'there is no field {selector}')


def text(r, selector='body'):
    return r.s.run('return document.querySelector(arguments[0])?.innerText ?? ""', selector) or ''


def shows(r, words, selector='body', timeout=20):
    return wait(lambda: words in text(r, selector), timeout)


def api(r, call, *args):
    """What a command answers, run as the account shown."""
    script = f"""const done = arguments[arguments.length - 1], {{ api, teams }} = window.__nuzky, account = teams.getState().view.account;
Promise.resolve().then(() => {call}).then((v) => done({{ok: v ?? null}})).catch((e) => done({{error: String(e?.message ?? e)}}));"""
    from e2e.harness import webdriver
    answer = webdriver('POST', r.s.path + '/execute/async', {'script': script, 'args': list(args)})
    if 'error' in answer:
        raise RuntimeError(answer['error'])
    return answer['ok']


def sign_in(r, email):
    account.browse(r, 'email', email)
    (r.work / 'fake-account-cookies.json').unlink(missing_ok=True)
    r.s.run("window.__nuzky.openSettings('account')")
    wait(lambda: 'Continue with email' in account.view(r).get('text', ''), 15)
    account.click(r, 'Continue with email')
    if not wait(lambda: email in account.view(r).get('text', '') and 'Teams' in account.view(r)['text'], 25):
        raise RuntimeError(f'{email} was not signed in: {account.view(r)}')


def sign_out(r):
    r.s.run("window.__nuzky.openSettings('account')")
    wait(lambda: 'Sign out' in account.view(r).get('text', ''), 10)
    account.click(r, 'Sign out')
    wait(lambda: 'Continue with email' in account.view(r).get('text', ''), 15)


def logo(path, colour='#ff5a1f', back='#111114', words='ALPINE CO.', size=(1600, 900)):
    from PIL import Image, ImageDraw, ImageFont
    image = Image.new('RGBA', size, back)
    draw = ImageDraw.Draw(image)
    (w, h), u = size, min(size) / 9
    x, y = w / 2, h / 2 - u * 0.4
    draw.polygon([(x - 2.4 * u, y + u), (x - 0.7 * u, y - 1.2 * u), (x + 0.9 * u, y + u)], fill=colour)
    draw.polygon([(x + 0.1 * u, y - 0.4 * u), (x + 0.9 * u, y - 1.2 * u), (x + 2.6 * u, y + u), (x + 1.3 * u, y + u)], fill=colour)
    if words:
        font = ImageFont.truetype(str(account.ROOT / 'assets/fonts/inter/Inter[opsz,wght].ttf'), int(u * 0.8))
        draw.text((x, y + 2.1 * u), words, fill='white', font=font, anchor='mm')
    path.parent.mkdir(parents=True, exist_ok=True)
    image.save(path)
    return path


def song(path, seconds=12, hertz=220):
    path.parent.mkdir(parents=True, exist_ok=True)
    subprocess.run(['ffmpeg', '-v', 'error', '-y', '-f', 'lavfi', '-i', f'sine=f={hertz}:d={seconds}:r=48000', '-c:a', 'aac', '-b:a', '96k', str(path)], check=True)
    return path


def setup(r):
    # A team asks the account often, and each renewed sign-in counts against the server's limit.
    account.setup(r, ())
    r.env['NUZKY_YTDLP'] = str(r.work / 'no-yt-dlp')
