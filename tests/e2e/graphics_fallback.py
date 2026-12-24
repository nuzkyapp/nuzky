"""No graphics adapter opens at first: the preview says to update the graphics driver instead of staying black. Then all
but the first one open, as after a driver update: moving the playhead brings the picture back without a restart, an
export works, and the log names the adapter that did not open and the one used instead."""
import subprocess

from e2e.harness import CLI, MACOS, export, flow, preview_brightness, wait

ALERT = "return document.querySelector('section[aria-label=Preview] [role=alert]')?.textContent ?? ''"


def setup(r):
    r.refused = r.work / 'refused-adapters'
    r.refused.write_text('99')
    r.env['NUZKY_TEST_REFUSE_GPUS'] = str(r.refused)
    video = r.work / 'bright.mp4'
    subprocess.run(['ffmpeg', '-v', 'error', '-y', '-f', 'lavfi', '-i', 'testsrc2=s=1080x1920:r=30:d=3', '-c:v', 'libx264',
                    '-pix_fmt', 'yuv420p', str(video)], check=True)
    project = r.work / 'data/nuzky/projects/bright.nuzky'
    subprocess.run([str(CLI), 'new', str(project), str(video)], env=r.env, check=True, capture_output=True)


def log_text(r):
    return ''.join(p.read_text(errors='replace') for p in sorted((r.work / 'data/nuzky/logs').glob('nuzky*.log')))


@flow('graphics_fallback', 'When no graphics adapter opens, the preview says to update the graphics driver; once another one than '
      'the first opens, moving the playhead brings the picture back without a restart and the export works', before=setup)
def graphics_fallback(r):
    said = wait(lambda: r.s.run(ALERT))
    r.shot('no-adapter')
    r.check('the preview says what to do', said and 'Update the graphics driver' in said and 'move the playhead' in said, said)
    # A Mac has one adapter, which has to open itself.
    r.refused.write_text('0' if MACOS else '1')
    r.seek(1_000_000)
    r.check('moving the playhead brings the preview back', wait(lambda: r.s.run(ALERT) == ''), r.s.run(ALERT))
    bright = wait(lambda: (r.shot('second-adapter'), preview_brightness(r, r.work / 'second-adapter.png', 0.5))[1] > 40, 10)
    r.check('the picture is drawn again', bright)
    r.check('the export works on the other adapter', export(r, 'out.mp4').stat().st_size > 10_000)
    if MACOS:
        return
    log = log_text(r)
    r.check('the log names the adapter that did not open and the one used instead',
            'did not open' in log and 'instead' in log, [l for l in log.splitlines() if 'GPU' in l][-6:])
