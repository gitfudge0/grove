"""Exercise one executable under Linux Xvfb with a disposable HOME and project.

Requires Xvfb, libXtst, xprop, ImageMagick import, Git and a built Grove.
Pass --web after the binary path to check browser handoff with Chromium.
Pass --update-from OLD_BINARY to exercise a managed upgrade across two builds.
Add --idle to check automatic replacement with an unused web listener.
Set GROVE_CAPTURE_DIR to retain screenshots. XVFB overrides the server path.
"""
import os, subprocess as sp, tempfile, time, json, ctypes as c, pathlib as pl, sys, shutil
P = pl.Path
bin = str(P(sys.argv[1] if len(sys.argv) > 1 else 'target/debug/grove').resolve())
root = P(tempfile.mkdtemp(prefix='grove-qa-'))
out = P(os.environ.get('GROVE_CAPTURE_DIR', root))
out.mkdir(exist_ok=True, parents=True)
repo = root / 'desktop-project'
sp.run(['git', 'init', '-q', str(repo)], check=True)
display = os.pipe()
x = sp.Popen([os.environ.get('XVFB', 'Xvfb'), '-displayfd', str(display[1]), '-screen', '0', '1360x860x24', '-nolisten', 'tcp'], pass_fds=[display[1]])
os.close(display[1])
number = os.read(display[0], 32).decode().strip()
assert number
env = dict(os.environ, DISPLAY=':' + number, GROVE_ISOLATED_QA='1', GROVE_CONFIG_DIR=str(root / 'private'), HOME=str(root), SHELL='/bin/bash', GPUI_X11_SCALE_FACTOR='1', XDG_CONFIG_HOME=str(root / 'config'), XDG_DATA_HOME=str(root / 'data'), XDG_CACHE_HOME=str(root / 'cache'))
for var in ('WAYLAND_DISPLAY', 'WAYLAND_SOCKET', 'DBUS_SESSION_BUS_ADDRESS', 'XAUTHORITY'):
    env.pop(var, None)

def cmd(*args, body=None):
    return sp.check_output([bin, 'server', *args], input=body, env=env, timeout=18, text=True).strip()

def launch():
    return sp.Popen([bin], env=env, stdout=log, stderr=log)

def capture(name):
    sp.run(['import', '-display', env['DISPLAY'], '-window', 'root', str(out / (name + '.png'))], env=env, timeout=30, check=True)

def wait_for_frame(gui, name):
    # The server socket can be ready well before the renderer, especially
    # with software rendering. Xvfb starts with a solid root window.
    deadline = time.monotonic() + 30
    while time.monotonic() < deadline:
        if gui.poll() is not None:
            raise RuntimeError(f'Grove exited before painting {name} ({gui.returncode})')
        capture(name)
        colors = sp.check_output(['identify', '-format', '%k', out / (name + '.png')],
                                 env=env, timeout=10, text=True)
        if int(colors) > 1:
            return
        time.sleep(.2)
    raise TimeoutError(f'Grove did not paint {name}')

def open_display():
    lib = c.CDLL('libX11.so.6')
    lib.XOpenDisplay.restype = c.c_void_p
    d = c.c_void_p(lib.XOpenDisplay(env['DISPLAY'].encode()))
    assert d.value
    return lib, d

def dismiss_walkthrough():
    # A fresh profile can show the release walkthrough. Escape also works
    # when the example is still loading and needs no slide-specific bounds.
    lib, d = open_display()
    test = c.CDLL('libXtst.so.6')
    lib.XKeysymToKeycode.restype = c.c_ubyte
    escape = lib.XKeysymToKeycode(d, 0xff1b)  # XK_Escape
    assert escape
    for pressed in (1, 0):
        test.XTestFakeKeyEvent(d, escape, pressed, 0)
        lib.XSync(d, 0)
    lib.XCloseDisplay(d)

def click(x, y):
    lib, d = open_display()
    test = c.CDLL('libXtst.so.6')
    test.XTestFakeMotionEvent(d, -1, x, y, 0)
    lib.XSync(d, 0)
    time.sleep(0.25)
    for state in (1, 0):
        test.XTestFakeButtonEvent(d, 1, state, 0)
        lib.XSync(d, 0)
        time.sleep(0.1)
    lib.XCloseDisplay(d)
    time.sleep(1)

def close(gui):
    lib, d = open_display()
    lib.XDefaultRootWindow.restype = c.c_ulong
    win = lib.XDefaultRootWindow(d)
    ul = c.c_ulong
    child = c.POINTER(ul)()
    n = c.c_uint()
    assert lib.XQueryTree(d, win, c.byref(ul()), c.byref(ul()), c.byref(child), c.byref(n))
    lib.XInternAtom.restype = ul
    protocols = lib.XInternAtom(d, b'WM_PROTOCOLS', 0)
    delete = lib.XInternAtom(d, b'WM_DELETE_WINDOW', 0)

    class Event(c.Structure):
        _fields_ = [('type', c.c_int), ('serial', ul), ('send', c.c_int), ('display', c.c_void_p), ('window', ul), ('msg', ul), ('fmt', c.c_int), ('data', ul * 5), ('pad', ul * 20)]
    for i in range(n.value):
        id = child[i]
        props = sp.check_output(['xprop', '-id', str(id), 'WM_PROTOCOLS'], env=env, text=True)
        if 'WM_DELETE_WINDOW' in props:
            e = Event(33, 0, 1, d, id, protocols, 32, (ul * 5)(delete, 0, 0, 0, 0))
            lib.XSendEvent(d, id, 0, 0, c.byref(e))
    lib.XFlush(d)
    lib.XCloseDisplay(d)
    assert gui.wait(timeout=10) == 0


def check_update(previous, idle):
    global gui
    old = sp.Popen([previous, 'server', 'serve', '--desktop'], env=env, stdout=log, stderr=log)
    try:
        for _ in range(160):
            if (root / 'private/runtime.sock').exists():
                break
            assert old.poll() is None
            time.sleep(.1)
        cmd('add', str(repo))
        before = json.loads(cmd('status'))
        assert before['managed'] and before['pid'] == old.pid
        cmd('web-start', '--web', '127.0.0.1:0')
        url = cmd('web-url')
        if idle:
            assert before.get('package_update')
            gui = launch()
        else:
            target = dict(generation=before['generation'], session=0, project=str(repo),
                          checkout=str(repo), turn=None, revision='')
            event = json.loads(cmd('request', body=json.dumps(dict(
                op={'Launch':'Terminal'}, target=target, id='w' * 43))))
            assert 'Started' in event
            gui = launch()
            wait_for_frame(gui, 'update-confirm')
            click(694, 498)  # Later
            capture('update-later')
            assert json.loads(cmd('status'))['generation'] == before['generation']
            assert json.loads(cmd('list'))['State']['sessions'][0][0] == event['Started'][1]
            close(gui)
            gui = launch()
            wait_for_frame(gui, 'restart-confirm')
            click(794, 498)  # Restart and update
        old.wait(timeout=15)
        for _ in range(100):
            try:
                after = json.loads(cmd('status'))
                if after['generation'] != before['generation'] and cmd('web-url') == url:
                    break
            except sp.CalledProcessError:
                pass
            time.sleep(.2)
        else:
            raise AssertionError('Grove did not restore web access')
        assert after['managed'] and int(after['build']) > int(before['build'])
        assert json.loads(cmd('web-status'))['local']
        assert str(repo) in json.loads(cmd('list'))['State']['projects']
        wait_for_frame(gui, 'update-recovered')
        close(gui)
        print('PASS automatic idle update restored the project and web URL' if idle else
              'PASS Later retained the terminal and restart restored the project and web URL')
    finally:
        if old.poll() is None:
            old.terminate()
            old.wait()


log = open(out / 'desktop.log', 'w')
gui = None
try:
    if '--update-from' in sys.argv:
        check_update(sys.argv[sys.argv.index('--update-from') + 1], '--idle' in sys.argv)
        sys.exit(0)
    gui = launch()
    for i in range(120):
        if (root / 'private/runtime.sock').exists():
            break
        if gui.poll() is not None:
            raise Exception('GUI exited early')
        time.sleep(0.1)
    state = json.loads(cmd('status'))
    print('auto-start', state, flush=True)
    cmd('add', str(repo))
    wait_for_frame(gui, 'gui-first')
    dismiss_walkthrough()
    view = json.loads(cmd('list'))['State']
    t = dict(generation=view['generation'], session=0, checkout=str(repo), project=str(repo), turn=None, revision='')

    def request(op, letter):
        return json.loads(cmd('request', body=json.dumps(dict(op=op, target=t, id=letter * 43))))
    # Open Terminal in the checkout panel. The sidebar + opens a Home shell.
    click(1052, 150)
    for _ in range(40):
        sessions = json.loads(cmd('list'))['State']['sessions']
        if sessions:
            break
        time.sleep(.1)
    capture('gui-launch')
    assert len(sessions) == 1 and sessions[0][2:4] == [str(repo), str(repo)], sessions
    t['session'] = sessions[0][0]
    # Wait for the GUI control lease to expire before using a second client.
    time.sleep(5.2)
    print('Input', request(dict(Input=list(b'export GROVE_QA_HANDOFF=finished; sleep 6; echo "$GROVE_QA_HANDOFF" > done\r')), 'y'), flush=True)
    close(gui)
    print('normal GUI close, server status', cmd('status'), flush=True)
    assert not (repo / 'done').exists()
    for i in range(140):
        if (repo / 'done').exists():
            break
        time.sleep(0.1)
    assert (repo / 'done').read_text().strip() == 'finished'
    if '--web' in sys.argv[2:]:
        cmd('web-start', '--web', '127.0.0.1:0')
        browser_env = dict(env, GROVE_QA_GENERATION=state['generation'])
        browser_env.pop('GROVE_LIVE_PROVIDER', None)
        sp.run(['node', str(P(__file__).with_name('test-grove-web.mjs')), bin, '--handoff'],
               env=browser_env, check=True, timeout=80)
        assert (repo / 'browser').read_text().strip() == 'finished'
        cmd('web-stop')
    gui = launch()
    wait_for_frame(gui, 'gui-reopen')
    # Reopen the running session in the sidebar.
    click(127, 369)
    capture('gui-selection')
    after = json.loads(cmd('status'))
    assert state['generation'] == after['generation'] and state['pid'] == after['pid'] and (after['sessions'] == 1)
    assert json.loads(cmd('list'))['State']['sessions'][0][0] == t['session']
    print('Reattached to same server with terminal', after, flush=True)
    close(gui)
finally:
    if gui and gui.poll() is None:
        gui.terminate()
        gui.wait()
    if (root / 'private/runtime.sock').exists():
        try:
            cmd('stop')
        except Exception:
            pass
    x.terminate()
    x.wait()
    log.close()
    shutil.rmtree(root, ignore_errors=True)
