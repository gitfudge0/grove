"""Offline process-level test for local review and description snapshots."""
import base64
import hashlib
import json
import os
from pathlib import Path
import secrets
import subprocess as sp
import sys
import tempfile
import time


def provider():
    """Minimal Codex app-server protocol fixture. No network or real account."""
    thread = f"fixture-{os.getpid()}"
    for line in sys.stdin:
        msg = json.loads(line)
        if 'id' not in msg:
            continue
        method = msg['method']
        params = msg.get('params', {})
        result = {}
        if method == 'config/read':
            result = dict(config=dict(model_provider='fixture', mcp_servers={}))
        elif method in ('thread/start', 'thread/resume'):
            result = dict(model='fixture', modelProvider='fixture',
                          thread=dict(id=thread, status=dict(type='idle'), turns=[]))
        elif method == 'thread/sample':
            assert params['disableMcp'] is True
            assert params['expectedTurnId'] == 'seed'
            prompt = params['prompt']
            assert 'sample.txt' in prompt and '+maple' in prompt
            if 'grove-description' in prompt:
                kind = 'grove-description'
                body = dict(title='Add a maple entry', types=['Enhancement'],
                            summary=['Show maple in the tree list.'], diagram=None,
                            files=[dict(path='sample.txt', title='Include maple',
                                        summary=['Add maple.'], category='Behavior')])
            else:
                assert 'grove-review' in prompt
                kind = 'grove-review'
                body = dict(summary='Reviewed the maple entry.',
                            reviewed_files=['sample.txt'], findings=[])
            result = dict(text=f"Complete.\n```{kind}\n{json.dumps(body)}\n```")
        else:
            result = dict(data=[], items=[], nextCursor=None)
        print(json.dumps(dict(id=msg['id'], result=result)), flush=True)
        if method == 'thread/shellCommand':
            assert params['command'] == 'exit 0'
            print(json.dumps(dict(method='turn/completed', params=dict(
                threadId=thread, turn=dict(id='seed', status='completed')))), flush=True)


def exercise(root, binary):
    repo = root / 'project'
    tools = root / '.local/bin'
    tools.mkdir(parents=True)
    fixture = tools / 'codex'
    fixture.write_text('#!/bin/sh\nexec "$PYTHON" "$FIXTURE" --provider\n')
    fixture.chmod(0o700)
    env = dict(HOME=str(root), SHELL='/bin/sh', PATH=f'{tools}:/usr/bin:/bin',
               FIXTURE=str(Path(__file__).resolve()), PYTHON=sys.executable,
               GROVE_CONFIG_DIR=str(root / 'private'), GROVE_ISOLATED_QA='1')
    sp.run(['git', 'init', '-q', repo], env=env, check=True)
    (repo / 'sample.txt').write_text('birch\n')
    sp.run(['git', 'add', 'sample.txt'], env=env, cwd=repo, check=True)
    sp.run(['git', '-c', 'user.name=Test', '-c', 'user.email=qa@example.invalid',
            'commit', '-qm', 'Initial'], env=env, cwd=repo, check=True)
    linked = root / 'secondary'
    sp.run(['git', 'worktree', 'add', '-qb', 'secondary', linked], env=env, cwd=repo, check=True)
    (repo / 'sample.txt').write_text('maple\n')

    def cli(*args, data=None):
        return sp.check_output([binary, 'server', *args], env=env, cwd=root,
                               text=True, input=data, timeout=12)

    def request(target, op):
        body = dict(target=target, op=op, id=secrets.token_urlsafe(32))
        try:
            return json.loads(cli('request', data=json.dumps(body)))
        except sp.CalledProcessError as error:
            raise AssertionError(error.output) from None

    def read(target):
        rows = request(target, {'Artifacts': {'List': {'offset': 0}}})['Artifacts']['List']['rows']
        if not rows:
            return None
        assert len(rows) == 1, rows
        row = rows[0]
        chunk = request(target, {'Artifacts': {'Read': {'id': row['id'], 'offset': 0}}})['Artifacts']['Chunk']
        data = base64.urlsafe_b64decode(chunk['data'] + '===')
        assert len(data) == chunk['total']
        assert list(hashlib.sha256(data).digest()) == chunk['sha256']
        assert b'maple' in data.lower()
        metadata = chunk['plan']
        assert metadata['token'] and metadata['revision']
        assert metadata['change']['preview'] is None
        assert 'maple' in metadata['change']['markdown'].lower()
        return chunk['sha256'], metadata['revision'], metadata['token']

    expected = {}
    for restart in (False, True):
        server = sp.Popen([binary, 'server', 'serve'], env=env, cwd=root)
        try:
            for _ in range(100):
                if (root / 'private/runtime.sock').exists():
                    break
                time.sleep(.05)
            if not restart:
                empty = json.loads(cli('list'))['State']
                assert not empty['projects'] and empty['projectless_home'] == str(root)
                home = dict(generation=empty['generation'], session=0, project='',
                            checkout=str(root), turn=None, revision='')
                home['session'] = request(home, {'Launch': 'Codex'})['Started'][1]
                assert request(home, 'Inspect')['State']['selected'] == home['session']
                cli('add', str(repo))
            state = json.loads(cli('list'))['State']
            target = dict(generation=state['generation'], session=0, project=str(repo),
                          checkout=str(repo), turn=None, revision='')
            if restart:
                assert list(state['session_roots'].values()) == [[str(linked)]], state['session_roots']
                print('PASS scoped Codex start and worktree links after restart')
                projectless = [row for row in state['sessions'] if not row[3]]
                assert len(projectless) == 1 and projectless[0][2] == str(root), state['sessions']
                session = projectless[0][0]
                selected = request(dict(home, generation=state['generation'], session=session), 'Inspect')['State']
                assert selected['selected'] == session and selected['session_cards'][str(session)]['project'] == 'No project'
                current = dict(home, generation=state['generation'], session=session)
                request(current, 'FinishSession')
                destination = dict(current, session=0)
                history = request(destination, {'Archive': {'List': 0}})['Archive']['rows']
                assert len(history) == 1
                assert not request(target, {'Archive': {'List': 0}})['Archive']['rows']
                time.sleep(5.1)  # Release the closing client's control lease.
                reopened = request(destination, {'Archive': {'Reopen': history[0]['token']}})['Started'][1]
                assert request(dict(destination, session=reopened), 'Inspect')['State']['selected'] == reopened
                print('PASS No project with an empty workspace, registration, restart and history reopen')
                found = [read(dict(target, session=row[0])) for row in state['sessions'] if row[3]]
                assert sorted(filter(None, found)) == sorted(expected.values()), found
                print('PASS recovered both identical artifact digests after restart')
                return
            time.sleep(5.1)  # Release the projectless launch lease.
            target['session'] = request(target, {'Launch': 'Codex'})['Started'][1]
            for workflow in ('/review local', '/describe-changes local'):
                # A separate control connection waits out the previous five-second lease.
                time.sleep(5.1)
                started = request(target, {'Session': {'Changes': workflow}})
                result = dict(target, session=started['Started'][1])
                # Each request is a new process. The submitting client has exited.
                for _ in range(60):
                    time.sleep(.15)
                    digest = read(result)
                    if digest:
                        expected[workflow] = digest
                        break
                    conversation = request(result, 'Inspect')['State']['conversation']
                    assert not conversation['error'], conversation['error']
                else:
                    raise AssertionError((workflow, conversation['status']))
                print('PASS detached snapshot', workflow, flush=True)
            assert read(target) is None
            assert len(set(row[1] for row in expected.values())) == 1
            assert len(set(row[2] for row in expected.values())) == 2
            # A later edit must never rewrite the published snapshot.
            time.sleep(5.1)
            scoped = dict(target, session=0)
            scoped['session'] = request(scoped, {'Start': dict(agent='Codex', model=None,
                prompt='Scope probe', roots=[str(repo), str(linked)])})['Started'][1]
            selected = request(scoped, 'Inspect')['State']
            assert selected['session_roots'][str(scoped['session'])] == [str(linked)]
            time.sleep(1)
            (repo / 'sample.txt').write_text('pine\n')
        finally:
            if server.poll() is None:
                try:
                    cli('stop')
                    server.wait(timeout=8)
                finally:
                    if server.poll() is None:
                        server.kill()
                        server.wait()


if __name__ == '__main__':
    if sys.argv[1:] == ['--provider']:
        provider()
    else:
        with tempfile.TemporaryDirectory() as directory:
            exercise(Path(directory), str(Path(sys.argv[1]).resolve()))
