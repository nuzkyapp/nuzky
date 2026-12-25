#!/usr/bin/env python3
"""Makes the samples of the voices of Read aloud, assets/voices/<voice>.ogg, with the command line of this checkout.

  python3 -I scripts/build-voices.py <nuzky binary> <folder with the voices' models> [voice id...]

Each sample is the voice saying its own sentence as it sounds in the app, encoded as Opus by FFmpeg. The binary works in
a folder of its own, so nobody's projects are touched.
"""
import hashlib
import json
import os
import pathlib
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / 'assets/voices'


def main():
    binary, models, chosen = pathlib.Path(sys.argv[1]).resolve(), pathlib.Path(sys.argv[2]).resolve(), sys.argv[3:]
    listed = OUT / 'manifest.json'
    known = {entry['voice']: entry for entry in json.loads(listed.read_text())} if listed.exists() else {}
    with tempfile.TemporaryDirectory(prefix='nuzky-voices-') as folder:
        work = pathlib.Path(folder)
        data, project = work / 'data', work / 'project.json'
        data.mkdir()
        (data / 'models').symlink_to(models)
        env = os.environ | {'NUZKY_DATA_DIR': str(data), 'HOME': str(work), 'XDG_CACHE_HOME': str(work / 'cache'),
                            'NUZKY_DEPS': os.environ.get('NUZKY_DEPS', str(pathlib.Path.home() / '.cache/nuzky/deps'))}

        def run(*args):
            return subprocess.run([binary, *args], env=env, check=True, stdout=subprocess.PIPE, text=True).stdout

        run('new', project)
        voices = json.loads(run('voices'))
        for voice in voices:
            if chosen and voice['id'] not in chosen:
                continue
            before = set((data / 'recordings').glob('*.wav'))
            said = json.loads(run('read-aloud', project, voice['sample_text'], '--voice', voice['id']))
            [sound] = set((data / 'recordings').glob('*.wav')) - before
            file = OUT / f"{voice['id']}.ogg"
            subprocess.run(['ffmpeg', '-v', 'error', '-y', '-i', sound, '-map_metadata', '-1', '-c:a', 'libopus',
                            '-b:a', '40k', '-fflags', '+bitexact', '-flags', '+bitexact', file], check=True)
            known[voice['id']] = {'voice': voice['id'], 'file': file.name, 'says': voice['sample_text'],
                                  'durationUs': said['end_us'] - said['start_us'],
                                  'sha256': hashlib.sha256(file.read_bytes()).hexdigest()}
    manifest = [known[voice['id']] for voice in voices if voice['id'] in known]
    (OUT / 'manifest.json').write_text(json.dumps(manifest, indent=2, ensure_ascii=False) + '\n')


if __name__ == '__main__':
    main()
