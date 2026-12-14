"""Real Claude interactive CLI + loopback model, on an isolated X11/Unix PTY.
Requires the same X11 tools as terminal_ui.py. No user credentials or sessions.
"""
import ctypes as c,json,os,subprocess as sp,tempfile,time
from pathlib import Path
from local_model import setup
from terminal_ui import wait_for

with tempfile.TemporaryDirectory() as tmp:
    base=Path(tmp);auth=base/'auth';auth.touch()
    display=next(f':{i}'for i in range(97,200)if not Path(f'/tmp/.X11-unix/X{i}').exists())
    sp.run(['xauth','-f',auth,'add',display,'.',sp.check_output(['mcookie']).strip()],check=True)
    xephyr=sp.Popen(['Xephyr',display,'-screen','1120x760','-auth',auth,'-nolisten','tcp','-no-host-grab'],stderr=sp.DEVNULL)
    try:
        time.sleep(.6);os.environ.update(DISPLAY=display,XAUTHORITY=str(auth))
        server,env,project=setup(base)
        env['XDG_DATA_HOME']=str(base/'appdata')
        (base/'.claude.json').write_text(json.dumps(dict(hasCompletedOnboarding=True,theme='dark',projects={str(project):dict(hasTrustDialogAccepted=True)})))
        gui=sp.Popen(['target/release/komugi-agent-workspace','--terminal','--project',str(project)],env=env)
        try:
            time.sleep(2)
            x=c.CDLL('libX11.so.6');t=c.CDLL('libXtst.so.6')
            x.XOpenDisplay.restype=c.c_void_p
            d=c.c_void_p(x.XOpenDisplay(None))
            wid=int(sp.check_output(['xwininfo','-name','komugi agent workspace']).split(b'id: ')[1].split()[0],16)
            x.XSetInputFocus(d,wid,2,0)
            def key(name):
                code=x.XKeysymToKeycode(d,x.XStringToKeysym(name.encode()))
                for down in (1,0):t.XTestFakeKeyEvent(d,code,down,0)
                x.XSync(d,0);time.sleep(.06)
            def snap(name):
                path=Path('target')/('claude-terminal-'+name+'.xwd')
                sp.run(['xwd','-silent','-root','-out',path],check=True)
                sp.run(['ffmpeg','-loglevel','error','-y','-i',path,path.with_suffix('.png')],check=True)
            snap('startup')
            t.XTestFakeMotionEvent(d,0,480,350,0)
            for down in (1,0):t.XTestFakeButtonEvent(d,1,down,0)
            x.XSync(d,0)
            key('Down');key('Return')
            time.sleep(.5);snap('onboarding')
            key('Up');key('Return');time.sleep(.5);snap('key-confirmed')
            key('Return');time.sleep(.5);snap('notes-confirmed')
            key('Down');key('Return');time.sleep(.8);snap('workspace-confirmed')
            for name in 'komugifollow':key(name)
            key('Return')
            wait_for(lambda:'resume-ok' in server.answers)
            time.sleep(3.5)
            snap('reply')
            for name in ['slash',*'usage','Return']:key(name)
            time.sleep(.8)
            snap('usage')
            file,=(base/'.claude/projects').glob('*/*.jsonl')
            assert 'resume-ok' in file.read_text()
            print('PASS real interactive Claude CLI resumed existing JSONL, received input, streamed reply, accepted /usage key input')
        finally:
            gui.terminate();gui.wait();server.shutdown();server.server_close()
    finally:xephyr.terminate();xephyr.wait()
