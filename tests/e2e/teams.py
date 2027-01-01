"""Teams on the home screen, against the real account server in its test mode with two people. Alex makes a team with their
own rule, invites Marta and shares a logo; Marta, on the same computer after Alex signs out, finds it in Team home, starts a
video from the team's template and accepts what the AI suggests for the team's style; Alex sees who changed what, removes
Marta, and Marta's video stays with them as a personal one."""
import http.cookiejar, json, re, subprocess, time, urllib.error, urllib.parse, urllib.request
from pathlib import Path

from e2e import account, account_sync
from e2e.account_sync import OtherComputer
from e2e.harness import WINDOW, Bridge, flow, wait, webdriver
from e2e.home import resize
from e2e.relink import ANSWER_FILE_DIALOG
from e2e.templates import PROJECT, video

ALEX, MARTA = 'alex@alpine.example.test', 'marta@alpine.example.test'
CLICK = """const [scope, text, exact] = arguments;
const names = (b) => [b.getAttribute('aria-label'), b.innerText.trim(), b.querySelector('.truncate')?.innerText].filter(Boolean);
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
    before, account_sync.EMAIL = account_sync.EMAIL, email
    try:
        return run()
    finally:
        account_sync.EMAIL = before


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


def tab(r, name):
    click(r, name, f'{MAIN} [role=tablist]')


def signed_in_team(r):
    """The team the home screen shows, once this computer knows it."""
    return wait(lambda: r.s.run('return window.__nuzky.teams.getState().shown') or r.s.run(
        'const v = window.__nuzky.teams.getState().view; return v?.teams[0]?.team.id ?? null'), 20)


def switch(r, name):
    """Chooses whose things the home screen shows."""
    r.s.run("window.__nuzky.store.setState({view: 'home'})")
    click(r, 'Showing: ')
    click(r, name, '[role=menu]')


@flow('teams', 'A team from the home screen: made with a rule of its founder, joined from the invitation, its logo and '
      "template arrive with the other person, who starts a video from it and accepts the AI's rule for everyone, sees who "
      'changed what, and keeps the video as a personal one once removed', before=setup, needs=account.needs, home=True)
def teams_flow(r):
    try:
        resize(r, *WINDOW)
        dialog = '[role=dialog][aria-labelledby=team-dialog-title]'
        r.check('nobody without a team sees any of it on the home screen',
                not r.s.run("return !!document.querySelector('[data-team-switcher]')") and 'Your style' in text(r, 'nav'))
        account_sync.set_style(r, '# How I edit\n\n## Your rules\n- **Captions:** Two lines at most.\n- Keep every laugh.\n')
        sign_in(r, ALEX)
        click(r, 'New team…', '[data-settings]')
        r.check('New team shows word for word what would leave the computer',
                shows(r, 'Two lines at most.', f'{dialog} [data-leaves]') and 'Keep every laugh.' in text(r, f'{dialog} [data-leaves]'))
        r.s.run("[...document.querySelectorAll('[data-leaves] input')].at(-1).click()")
        fill(r, f'{dialog} input[data-autofocus]', 'Alpine Co.')
        click(r, 'Make team', dialog)
        r.check('the team opens with the chosen rule and without the one left out',
                shows(r, 'Two lines at most.', MAIN) and 'Keep every laugh' not in text(r, MAIN), text(r, MAIN))
        team = signed_in_team(r)

        tab(r, 'Style')
        fill(r, '[data-new-rule]', 'Always end on the logo')
        r.s.run("document.querySelector('[data-new-rule]').dispatchEvent(new KeyboardEvent('keydown', {key: 'Enter', bubbles: true}))")
        r.check('a rule about nothing in particular joins the style', shows(r, 'Always end on the logo', f'{MAIN} section[aria-label=Rules]'), text(r, MAIN))

        logo(r.work / 'Alpine logo.png')
        r.s.run(ANSWER_FILE_DIALOG, [str(r.work / 'Alpine logo.png')])
        tab(r, 'Images')
        click(r, 'Add images', MAIN)
        r.check('a picked logo joins the team', shows(r, 'Alpine logo', MAIN))
        r.s.call('window.__nuzky.newProjectFromMedia([arguments[0]])', str(video(r.work / 'clip.mp4', 'orange', 3)))
        wait(lambda: any(t['clips'] for t in r.state()['tracks']), 20)
        r.wait_saved()
        r.s.run("window.__nuzky.store.setState({view: 'home'})")
        api(r, """api.templatePlan(window.__nuzky.store.getState().snap.path).then((plan) =>
            api.saveTemplate(window.__nuzky.store.getState().snap.path, 'Customer story', [{clipId: plan.clips[0].clipIds[0], name: 'The face'}], false))
            .then((saved) => api.teamShareTemplate(account, arguments[0], saved.id, {empty: [], origins: []}, true))""", team)

        tab(r, 'People')
        fill(r, '[data-invite]', MARTA)
        click(r, 'Send invitation', MAIN)
        r.check('the invitation waits under the people', shows(r, MARTA, f'{MAIN} section[aria-label=Invited]'))
        marta = Person(r.endpoints['url'], r.endpoints['mail'], MARTA)
        r.check('accepting it in the browser joins the team', marta.accept() == team)
        r.check('everything reached the account', wait(lambda: api(r, 'api.teamsView()')['teams'][0]['sync']['state'] == 'upToDate', 20))

        sign_out(r)
        r.check('signed out, this computer shows no team', wait(lambda: not r.s.run("return !!document.querySelector('[data-team-switcher]')"), 10))
        sign_in(r, MARTA)
        account.close_settings(r)
        switch(r, 'Alpine Co.')
        click(r, 'Team home', 'nav')
        arrived = shows(r, 'Customer story', MAIN) and shows(r, 'Alpine logo', MAIN) and shows(r, 'Two lines at most.', MAIN)
        r.check("the other person finds the logo, the template and the rule in Team home", arrived, text(r, MAIN))
        r.check('a member can not invite', 'Invite' not in text(r, MAIN))
        r.shot('team-home')

        wait(lambda: r.s.run("return !!window.__nuzky.teams.getState().items[arguments[0]]?.every((e) => e.file === 'here')", team), 20)
        tab(r, 'Templates')
        click(r, 'Customer story, template', MAIN)
        r.check("the team's template opens as a video of the team with its shot empty",
                wait(lambda: r.s.run(PROJECT).get('team', {}).get('id') == team and any(a.get('emptyShot') for a in r.s.run(PROJECT)['assets']), 20), r.s.run(PROJECT).get('team'))
        r.wait_saved()

        agent = Bridge(r, r.s.run('return window.__nuzky.store.getState().snap.path'))
        try:
            answer = agent.rpc('tools/call', {'name': 'change_style', 'arguments': {'action': {'type': 'setOwn', 'text': 'Hold the logo for 1.5 s at the end.'}}})
        finally:
            agent.close()
        r.s.run("window.__nuzky.store.setState({view: 'home'})")
        r.check('what the AI suggests waits on Team home, with a count beside it',
                wait(lambda: r.s.run("return document.querySelector('nav [aria-label=\"1 suggested change waits\"]')?.innerText") == '1', 15), answer)
        click(r, 'Team home', 'nav')
        click(r, 'AI suggests a change', MAIN)
        r.check('and shows on Style', shows(r, 'Hold the logo for 1.5 s', f'{MAIN} [data-proposal]'))
        r.shot('proposal')
        click(r, 'Accept for the team', MAIN)
        r.check('accepted, it is a rule of the team',
                wait(lambda: 'Hold the logo' in text(r, f'{MAIN} section[aria-label=Rules]') and not text(r, f'{MAIN} [data-proposal]'), 10))
        r.check('and reaches the account under the name of who accepted it', wait(lambda: any(
            i['kind'] == 'rule' and 'Hold the logo' in i['meta']['text'] and i['author'].startswith('marta')
            for i in marta.ask('GET', f'/teams/{team}/items')['items']), 20, 1))

        alex = Person(r.endpoints['url'], r.endpoints['mail'], ALEX)
        member = next(m['id'] for m in alex.ask('GET', f'/teams/{team}')['members'] if m['email'] == MARTA)
        alex.ask('DELETE', f'/teams/{team}/members/{member}')
        api(r, 'api.teamsSyncNow()')
        r.check("once removed, the team is gone from the home screen",
                wait(lambda: not r.s.run("return !!document.querySelector('[data-team-switcher]')") and 'Your style' in text(r, 'nav'), 20))
        r.check('and the videos made for it are among the personal ones, with a note',
                shows(r, "You're no longer in Alpine Co.", 'main') and wait(lambda: 'Was for Alpine Co.' in text(r, 'main'), 10), text(r, 'main'))
        r.shot('removed')
        click(r, 'Make them personal', '[data-left-team]')
        r.check('made personal, it no longer names the team', wait(lambda: 'Alpine Co.' not in text(r, 'main'), 10), text(r, 'main'))
    finally:
        if r.server.poll() is None:
            r.server.terminate()
            r.server.wait(timeout=10)
