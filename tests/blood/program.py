"""The program itself: how it ends, starts again after a crash, and what it does on its own."""
import json
import os
import signal
import subprocess
import time

from app import Failed, clips
from editing import cut
from rig import ASK_FIRST, EXPORT, SAMPLE, Agent, Person, journey, served


def kept(app):
    return len([c for t in json.loads(app.path.read_text())["tracks"] for c in t["clips"]])


def markers(app):
    return list((app.data / "logs").glob("running-*"))


@journey("after a crash the next start says so and has the project as it was last saved")
def killed():
    with Person() as app:
        app.begin(SAMPLE)
        cut(app)
        app.saved()
        time.sleep(1)
        app.kill()
        app.again()
        assert len(app.clips()) == 2
        app.sees("Nuzky closed unexpectedly. Your project is as it was last saved.")
        app.leave()
        app.again()
        assert "closed unexpectedly" not in app.outline()


@journey("closing with changes that cannot be saved says why first, and quits when it is closed again")
def save_fails():
    with Person() as app:
        app.begin(SAMPLE)
        app.saved()
        time.sleep(1.5)
        app.close()
        app.until("the projects", lambda s: s["page"] == "home")
        app.path.unlink()
        app.path.mkdir()
        app.close()
        app.sees("Your last changes could not be saved", "Free some disk space and close again")
        app.close()
        assert app.ended() == 0


@journey("Cmd+Q right after an edit saves it and ends in a moment, sending nothing while nobody signed in or agreed")
def quits():
    with served(lambda path: b"{}") as (url, asked):
        with Person(env={"NUZKY_ACCOUNT_ISSUER": url, "NUZKY_TELEMETRY_URL": url + "/t", "NUZKY_TELEMETRY_ROUND_MS": "200"}) as app:
            app.begin(SAMPLE)
            time.sleep(1.5)
            assert not asked, asked
            cut(app)
            began = time.monotonic()
            try:
                app.ask("quit")
            except Failed:
                pass
            assert app.ended() == 0 and time.monotonic() - began < 3 and kept(app) == 2


@journey("the system's signals to end save the last edit and leave no sign of a crash")
def signals():
    with Person() as app:
        app.begin(SAMPLE)
        for count, number in enumerate((signal.SIGTERM, signal.SIGINT, signal.SIGHUP), 2):
            cut(app, (count - 1) * 1_000_000)
            assert markers(app), "nothing marks the app as running"
            app.process.send_signal(number)
            code = app.ended()
            assert code == -number and kept(app) == count and not markers(app), (number, code, kept(app), markers(app))
            app.again()
            app.open(app.path)
            app.until("the project", lambda s: s["page"] == "editor" and len(clips(s)) == count)


@journey("a second start hands over to the first and ends")
def second_start():
    with Person() as app:
        app.begin(SAMPLE)
        env = {**os.environ, "HOME": str(app.home), "NUZKY_DATA_DIR": str(app.data), "XDG_RUNTIME_DIR": str(app.folder / "run"), "NUZKY_TEST_BRIDGE": "x" * 40}
        assert subprocess.run([app.program], env=env, timeout=20, capture_output=True).returncode == 0
        assert app.process.poll() is None and app.state()["page"] == "editor"


@journey("the log names the graphics card, and the note of an update is taken once")
def after_an_update():
    with Person() as app:
        app.begin(SAMPLE)
        app.until("the frame", lambda s: s.get("frame"))
        assert "Preview renderer on" in (app.data / "logs/nuzky.log").read_text()
        app.kill()
        note = app.data / "update-note.json"
        note.write_text('{"from":"0.1.0","view":"home","draft":""}')
        app.again()
        assert not note.exists()


@journey("an agent's own server reads the open project once Agent access is on, and a check of the command ends by itself")
def agent_access():
    with Person() as app:
        app.begin(SAMPLE)
        app.saved()
        app.kill()
        (app.data / "agent-access.json").write_text('{"atLaunch":true}')
        app.again()
        env = {"PATH": "/usr/bin:/bin", "HOME": str(app.home), "NUZKY_DATA_DIR": str(app.data), "XDG_RUNTIME_DIR": str(app.folder / "run"), "TMPDIR": str(app.folder), "NUZKY_VERIFY": "nonce"}
        checked = subprocess.run([app.program, "mcp", "--current", "--allow-write"], env=env, input=b"", capture_output=True, timeout=20)
        assert b"connection closed" in checked.stderr and b"APP_NOT_RUNNING" not in checked.stderr, checked.stderr
        with Agent(app, "--current") as agent:
            assert "spotlight-effect.mp4" in json.dumps(agent.call("get_state"))


@journey("the computer stays awake while Nuzky exports or its agent edits, one hold for all, and may sleep right after, also after a crash", limit=180)
def awake():
    from panel import Panel
    with Panel() as app:
        app.begin()

        def held(want, seconds=6):
            end = time.monotonic() + seconds
            while True:
                said = subprocess.run(["pmset", "-g", "assertions"], capture_output=True, text=True, check=True).stdout
                count = len([line for line in said.splitlines() if f"pid {app.process.pid}(" in line and "PreventUserIdleSystemSleep" in line])
                if count == want:
                    return
                assert time.monotonic() < end, f"{count} holds, not {want}:\n{said}"
                time.sleep(0.1)

        held(0)
        big = dict(resolution=2160, fps=60, quality="high")
        start = lambda name: app.req("StartExports", files=[{"path": str(app.place / name), "options": {**EXPORT, **big}}], expected_epoch=app.epoch, **ASK_FIRST)
        id = start("stopped.mp4")
        held(1)
        app.req("CancelJob", id=id)
        app.job(id, ends="cancelled")
        held(0)
        app.send("slow edit please")
        app.at_edit()
        held(1)
        app.click("ai-stop")
        app.quiet()
        held(0)
        start("killed.mp4")
        held(1)
        app.kill()
        held(0)
