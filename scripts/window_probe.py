import ctypes, os, subprocess, sys, time
from ctypes import wintypes
from pathlib import Path
u = ctypes.windll.user32
exe, work = Path(sys.argv[1]), Path(sys.argv[2])
work.mkdir(parents=True, exist_ok=True)
env = {**os.environ, 'NUZKY_DATA_DIR': str(work / 'data')}
failed = []
def check(name, ok, detail=''):
    print(('ok   ' if ok else 'FAIL ') + name, detail, flush=True)
    if not ok: failed.append(name)
def wait(f, t):
    end = time.time() + t
    while time.time() < end:
        r = f()
        if r: return r
        time.sleep(.2)
    return f()
def ps(cmd): return subprocess.run(['powershell', '-NoProfile', '-Command', cmd], capture_output=True, text=True).stdout.strip()
def log(): return '\n'.join(p.read_text('utf-8', 'replace') for p in work.rglob('nuzky.log'))
def nuzkys(): return [int(x) for x in ps("(Get-Process nuzky-app -ErrorAction SilentlyContinue).Id").split()]
def windows(pid=None):
    found = []
    @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    def each(h, _):
        p = wintypes.DWORD(); u.GetWindowThreadProcessId(h, ctypes.byref(p)); b = ctypes.create_unicode_buffer(200); u.GetWindowTextW(h, b, 200)
        if u.IsWindowVisible(h) and b.value and (pid is None or p.value == pid): found.append((h, b.value))
        return True
    u.EnumWindows(each, 0); return found
def main(pid): return next((h for h, t in windows(pid) if t == 'Nuzky'), None)
def webview(kind):
    test = "$_.CommandLine -match '--type=renderer'" if kind == 'renderer' else "$_.CommandLine -notmatch '--type='"
    return [int(x) for x in ps(f"(Get-CimInstance Win32_Process -Filter \"Name='msedgewebview2.exe'\" | ? {{ $_.CommandLine -match 'nuzky' -and {test} }}).ProcessId").split()]
def shot(name):
    ps(f"Add-Type -AssemblyName System.Windows.Forms,System.Drawing; $b=[System.Windows.Forms.Screen]::PrimaryScreen.Bounds; $i=New-Object System.Drawing.Bitmap $b.Width,$b.Height; [System.Drawing.Graphics]::FromImage($i).CopyFromScreen(0,0,0,0,$b.Size); $i.Save('{work / (name + '.png')}')")
def markers(): return [p.name for p in work.rglob('*') if p.is_file() and p.name.startswith('running')]

first = subprocess.Popen([str(exe)], env=env)
time.sleep(1)
early = subprocess.Popen([str(exe)], env=env); t = time.time()
check('a second start during the first one\'s start ends by itself', wait(lambda: early.poll() is not None, 20) and early.returncode == 0, f'{time.time() - t:.1f} s, code {early.returncode}')
h = wait(lambda: main(first.pid), 30)
check('the window opens', h)
wait(lambda: webview('renderer'), 30); time.sleep(5); shot('1-open')
r = wintypes.RECT(); u.GetWindowRect(h, ctypes.byref(r)); print('window', r.left, r.top, r.right, r.bottom, 'screen', u.GetSystemMetrics(0), u.GetSystemMetrics(1))
u.ShowWindow(h, 6); time.sleep(1); check('it is minimised', u.IsIconic(h))
second = subprocess.Popen([str(exe)], env=env); t = time.time()
check('a second start ends by itself', wait(lambda: second.poll() is not None, 15) and second.returncode == 0, f'{time.time() - t:.1f} s')
check('one Nuzky runs', nuzkys() == [first.pid], nuzkys())
check('its window is back', not u.IsIconic(h)); check('and in front', u.GetForegroundWindow() == h)
check('WM_QUERYENDSESSION without work lets Windows go on', u.SendMessageW(h, 0x11, 0, 0) == 1)
class MinMax(ctypes.Structure): _fields_ = [(n, wintypes.POINT) for n in ('reserved', 'maxsize', 'maxpos', 'min', 'max')]
m = MinMax(); u.SendMessageW(h, 0x24, 0, ctypes.byref(m)); check('the smallest window is about 800 x 500', 800 <= m.min.x <= 840 and 500 <= m.min.y <= 560, (m.min.x, m.min.y))
u.ShowWindow(h, 9); u.SetWindowPos(h, 0, 0, 0, m.min.x, m.min.y, 0x4); time.sleep(3); shot('1b-small'); u.ShowWindow(h, 3); time.sleep(2); shot('1c-maximised')
old = webview('renderer')
for p in old: subprocess.run(['taskkill', '/F', '/PID', str(p)], capture_output=True)
check('the page loads again', wait(lambda: 'loads again' in log() and webview('renderer') and webview('renderer') != old, 20), f'{old} -> {webview("renderer")}')
time.sleep(5); shot('2-page-back')
for p in webview('browser'): subprocess.run(['taskkill', '/F', '/PID', str(p)], capture_output=True)
dialog = wait(lambda: next((w for w, t in windows(first.pid) if 'stopped working' in t), None), 20)
check('a dialog says the window stopped', dialog); time.sleep(1); shot('3-dialog')
if dialog:
    u.SetForegroundWindow(dialog); time.sleep(.5); u.keybd_event(0x0D, 0, 0, 0); u.keybd_event(0x0D, 0, 2, 0)
new = wait(lambda: [p for p in nuzkys() if p != first.pid] if first.poll() is not None else None, 30)
check('Restart Nuzky starts a new one and ends the old', new, new)
if new:
    h = wait(lambda: main(new[0]), 30); check('with its window', h); time.sleep(6); shot('4-restarted')
    u.PostMessageW(h, 0x10, 0, 0); time.sleep(.3)
    third = subprocess.Popen([str(exe)], env=env)
    check('started while the last one quits, it opens', wait(lambda: main(third.pid), 40), nuzkys())
    check('on the same project', 'Cannot open' not in log())
    time.sleep(5); h = main(third.pid); u.PostMessageW(h, 0x10, 0, 0)
    check('it quits', wait(lambda: third.poll() is not None, 20)); check('and leaves no crash marker', not markers(), markers())
print('--- log'); print(log()[-5000:])
print('FAILED', failed); sys.exit(bool(failed))
