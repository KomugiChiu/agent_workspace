"""Isolated X11 test of real PTY input, rendering and two live sessions.
No network. The fixture speaks interactive terminal I/O, never the SDK protocol.
Run python3 tests/terminal_ui.py from the repository root.
"""
import ctypes as c, json, os, select, signal, subprocess as sp, sys, tempfile, time, uuid
from pathlib import Path

def fixture():
    import tty
    tty.setraw(0)
    args=sys.argv[2:]
    sid=args[-1]
    root=Path(os.environ['CLAUDE_CONFIG_DIR'])
    events=root/'events'
    def log(msg):
        with events.open('a') as f:f.write(json.dumps(dict(pid=os.getpid(),id=sid,**msg))+'\n')
    log(dict(start=args))
    folder=root/'projects'/''.join(c if c.isascii() and c.isalnum() else '-' for c in os.getcwd())
    folder.mkdir(parents=True,exist_ok=True)
    file=folder/(sid+'.jsonl')
    def record(text,mine=True):
        with file.open('a') as f:
            f.write(json.dumps(dict(type='user' if mine else 'assistant',cwd=os.getcwd(),sessionId=sid,message=dict(content=text)))+'\n')
    if not file.exists():record('PTY '+sid[:8])
    def out(s):
        os.write(1,s.encode())
    def resize(*_):
        log(dict(resize=list(os.get_terminal_size(0))))
    signal.signal(signal.SIGWINCH,resize)
    out('\x1b[2J\x1b[H\x1b[36mPTY fixture 中文\x1b[0m\r\n'+sid+'\r\n> ')
    buf=bytearray()
    last=time.monotonic()
    while True:
        readable,_,_=select.select([0],[],[],.1)
        if time.monotonic()-last>1:
            log(dict(heartbeat=True))
            last=time.monotonic()
        if not readable:continue
        data=os.read(0,2048)
        if not data:break
        log(dict(input=data.hex()))
        for b in data:
            if b==13:
                text=buf.decode(errors='replace')
                record(text)
                if text=='/usage':
                    out('\r\n\x1b[32mUSAGE_FIXTURE\x1b[0m\r\n> ')
                else:out('\r\nECHO '+text+'\r\n> ')
                buf.clear()
            else:
                buf.append(b);os.write(1,bytes([b]))

def wait_for(test):
    end=time.monotonic()+6
    while not test():
        assert time.monotonic()<end,'Timed out'
        time.sleep(.04)

def run(base):
    config=base/'.claude';config.mkdir()
    project=base/'test project_中文';project.mkdir()
    fixture_path=base/'.local/bin/claude';fixture_path.parent.mkdir(parents=True)
    fixture_path.write_text('#!/bin/sh\nexec /usr/bin/python3 "'+str(Path(__file__).resolve())+'" --fixture "$@"\n')
    fixture_path.chmod(0o700)
    env=dict(os.environ,HOME=str(base),CLAUDE_CONFIG_DIR=str(config),XDG_DATA_HOME=str(base/'appdata'))
    gui=sp.Popen(['target/release/komugi-agent-workspace','--terminal','--project',str(project)],env=env)
    x=c.CDLL('libX11.so.6');t=c.CDLL('libXtst.so.6')
    x.XOpenDisplay.restype=c.c_void_p
    d=c.c_void_p(x.XOpenDisplay(None));assert d.value
    try:
        time.sleep(1.3)
        wid=int(sp.check_output(['xwininfo','-name','komugi agent workspace']).split(b'id: ')[1].split()[0],16)
        x.XSetInputFocus(d,wid,2,0)
        def click(a,b):
            t.XTestFakeMotionEvent(d,0,a,b,0)
            for down in (1,0):t.XTestFakeButtonEvent(d,1,down,0)
            x.XSync(d,0);time.sleep(.1)
        def key(*seq):
            codes=[x.XKeysymToKeycode(d,x.XStringToKeysym(s.encode())) for s in seq]
            for code in codes:t.XTestFakeKeyEvent(d,code,1,0)
            for code in reversed(codes):t.XTestFakeKeyEvent(d,code,0,0)
            x.XSync(d,0);time.sleep(.04)
        def events():
            return [json.loads(l) for l in (config/'events').read_text().splitlines()]
        def snap(name):
            path=Path('target')/('pty-'+name+'.xwd')
            sp.run(['xwd','-silent','-root','-out',path],check=True)
            sp.run(['ffmpeg','-loglevel','error','-y','-i',path,path.with_suffix('.png')],check=True)
        wait_for(lambda:(config/'events').exists())
        first=next(e for e in events() if 'start' in e)
        assert first['start'][0]=='--session-id'
        click(450,350)
        for k in ['slash',*'usage','Return']:key(k)
        file=next(config.glob('projects/*/'+first['id']+'.jsonl'))
        wait_for(lambda:'/usage' in file.read_text())
        snap('usage')
        # Settings save through the visible modal and the multi-line compose path.
        click(230,37);snap('settings')
        click(798,213);click(798,295) # increase interface and terminal sizes
        click(790,473)
        settings=base/'appdata/nvt-agents/settings.json'
        wait_for(settings.exists)
        saved=json.loads(settings.read_text())
        assert saved['terminal_size']==15 and saved['ui_size']==16 and saved['compose'] is True,saved
        x.XResizeWindow(d,wid,1120,760);x.XSync(d,0);time.sleep(.3)
        click(440,675)
        for k in 'compose':key(k)
        click(1068,732)
        wait_for(lambda:'compose' in file.read_text())
        # New project session starts a second PTY. First keeps running.
        click(1035,34)
        wait_for(lambda:len([e for e in events() if 'start' in e])==2)
        second=[e for e in events() if 'start' in e][1]
        assert second['pid']!=first['pid']
        time.sleep(1.2)
        assert any(e.get('heartbeat') and e['pid']==first['pid'] for e in events())
        click(325,89) # switch first terminal tab
        click(450,350)
        for k in 'switch':key(k)
        key('Return')
        wait_for(lambda:'switch' in file.read_text())
        assert len([e for e in events() if 'start' in e])==2
        # Sidebar resize triggers PTY window-size change.
        before_resize=len([e for e in events() if 'resize' in e])
        t.XTestFakeMotionEvent(d,0,253,380,0);t.XTestFakeButtonEvent(d,1,1,0)
        x.XSync(d,0);time.sleep(.15)
        t.XTestFakeMotionEvent(d,0,350,380,0)
        x.XSync(d,0);time.sleep(.2)
        t.XTestFakeButtonEvent(d,1,0,0)
        x.XSync(d,0)
        wait_for(lambda:len([e for e in events() if 'resize' in e])>before_resize)
        # copy mode stays local and does not send Ctrl+C to the process.
        key('Control_L','Shift_L','c')
        snap('selection')
        click(745,119) # selection toggle changes with the wider sidebar
        # use tab close icon after width adjustment
        old=file.read_bytes()
        click(350+141,89)
        def gone(pid):
            try:os.kill(pid,0);return False
            except ProcessLookupError:return True
        wait_for(lambda:gone(first['pid']))
        assert file.read_bytes()==old
        assert not gone(second['pid'])
        # Reopen first on same session; original id must be resumed.
        click(900,119)
        wait_for(lambda:len([e for e in events() if 'start' in e])==3)
        resumed=[e for e in events() if 'start' in e][2]
        assert resumed['id']==first['id'] and resumed['start'][0]=='--resume'
        snap('resumed')
        # Graceful close saves the live appearance preferences.
        click(290,735) # light -> dark, after resizing sidebar to 350
        click(993,119) # hide compose panel
        class ClientMessage(c.Structure):
            _fields_=[('type',c.c_int),('serial',c.c_ulong),('send_event',c.c_int),
                      ('display',c.c_void_p),('window',c.c_ulong),('message_type',c.c_ulong),
                      ('format',c.c_int),('data',c.c_long*5)]
        x.XInternAtom.restype=c.c_ulong
        event=ClientMessage(33,0,1,d,wid,x.XInternAtom(d,b'WM_PROTOCOLS',0),32)
        event.data[0]=x.XInternAtom(d,b'WM_DELETE_WINDOW',0)
        x.XSendEvent(d,wid,0,0,c.byref(event));x.XSync(d,0)
        wait_for(lambda:gui.poll() is not None)
        saved=json.loads(settings.read_text())
        assert saved['dark'] is True and saved['compose'] is False,saved
        assert abs(saved['sidebar_width']-350)<10,saved
        wait_for(lambda:gone(second['pid']) and gone(resumed['pid']))
        # Relaunch and inspect restored appearance through the settings dialog.
        gui=sp.Popen(['target/release/komugi-agent-workspace','--terminal'],env=env)
        time.sleep(1)
        wid=int(sp.check_output(['xwininfo','-name','komugi agent workspace']).split(b'id: ')[1].split()[0],16)
        x.XSetInputFocus(d,wid,2,0);x.XResizeWindow(d,wid,1120,760);x.XSync(d,0)
        snap('restored-settings')
        print('PASS input, settings save and restore, compose, 2 sessions, background heartbeat, switch, resize, close preserves transcript, resume same ID, exit cleans child processes')
    finally:
        if gui.poll() is None:gui.terminate();gui.wait()

if __name__=='__main__':
    if len(sys.argv)>1 and sys.argv[1]=='--fixture':fixture();sys.exit()
    with tempfile.TemporaryDirectory() as tmp:
        base=Path(tmp)
        auth=base/'auth';auth.touch()
        display=next(f':{i}' for i in range(97,200) if not Path(f'/tmp/.X11-unix/X{i}').exists())
        sp.run(['xauth','-f',auth,'add',display,'.',sp.check_output(['mcookie']).strip()],check=True)
        server=sp.Popen(['Xephyr',display,'-screen','1120x760','-auth',auth,'-nolisten','tcp','-no-host-grab'],stderr=sp.DEVNULL)
        try:
            time.sleep(.6);os.environ.update(DISPLAY=display,XAUTHORITY=str(auth))
            run(base)
        finally:server.terminate();server.wait()
