"""Check the candidate MSI on its disposable Windows packaging runner."""
import filecmp
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time


def check_startup(exe, version, profile):
    env = dict(os.environ, GROVE_CONFIG_DIR=str(profile), GROVE_ISOLATED_QA='1',
               GROVE_TELEMETRY='off')

    def run(*args, **extra):
        # The desktop launches a long-lived host. An inherited pipe handle on
        # Windows can keep communicate() waiting for EOF even after a timeout.
        with tempfile.TemporaryFile() as output:
            subprocess.run([exe, *args], env=dict(env, **extra), stdout=output,
                           timeout=45, check=True)
            output.seek(0)
            return output.read().decode('utf-8').strip()

    actual = run('--version')
    expected = f'Grove {version}'
    if actual != expected and not (version.endswith('-dev') and actual.startswith(expected + '.g')):
        raise RuntimeError(f'Unexpected installed version: {actual!r}')
    print(f'Installed {actual}', flush=True)
    started = False
    try:
        output = run(GROVE_GPUI_SELFTEST='1')
        if 'GROVE_GPUI_SELFTEST:' not in output or not output.endswith(' OK'):
            raise RuntimeError(f'Incomplete GPUI startup: {output!r}')
        started = True
        status = json.loads(run('server', 'status'))
        if not status['managed'] or status['sharing'] or status['sessions']:
            raise RuntimeError('Expected a private, idle desktop host')
        print('Passed GPUI font and managed host checks', flush=True)
    finally:
        # Bootstrap creates the host before GPUI validates fonts. Its socket
        # may be a Windows reparse point, so check the private identity file.
        if started or (profile / 'machine-key.json').is_file():
            print('Stopping the isolated desktop host', flush=True)
            run('server', 'stop')
            deadline = time.monotonic() + 15
            while time.monotonic() < deadline:
                result = subprocess.run([exe, 'server', 'status'], env=env, timeout=5,
                                        stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
                if result.returncode:
                    break
                time.sleep(.1)
            else:
                raise RuntimeError('Desktop host did not shut down')


def main(msi, version):
    if sys.platform != 'win32' or os.environ.get('RUNNER_ENVIRONMENT') != 'github-hosted':
        raise RuntimeError('Run only on a disposable GitHub-hosted Windows runner')
    exe = Path(os.environ['LOCALAPPDATA']) / 'Grove' / 'grove.exe'
    if exe.exists():
        raise RuntimeError('Refusing to replace an existing Grove installation')

    def installer(action):
        print(f'Running msiexec {action} {msi.name}', flush=True)
        subprocess.run(['msiexec.exe', action, msi, '/qn', '/norestart'],
                       check=True, timeout=120)

    installer('/i')
    try:
        if not filecmp.cmp(exe, 'target/release/grove.exe', shallow=False):
            raise RuntimeError('Installed executable differs from the release build')
        with tempfile.TemporaryDirectory(dir=os.environ['RUNNER_TEMP']) as folder:
            check_startup(exe, version, Path(folder) / 'profile')
    finally:
        installer('/x')
    if exe.exists():
        raise RuntimeError('Uninstall left the executable behind')
    print('Passed per-user MSI installation, binary comparison and removal')


if __name__ == '__main__':
    main(Path(sys.argv[1]).resolve(strict=True), sys.argv[2])
