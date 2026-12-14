"""Real X11 Fcitx5 composition into the terminal and multiline editor.
Run with dbus-run-session -- python3 tests/terminal_ime.py.
Requires pinyin, Xephyr and XTest; uses isolated HOME/config and a PTY fixture.
"""
import ctypes as c,json,os,subprocess as sp,tempfile,time
from pathlib import Path
from terminal_ui import wait_for

def run(base):
    config=base/'.claude';config.mkdir()
    project=base/'project';project.mkdir()
    cli=base/'.local/bin/claude';cli.parent.mkdir(parents=True)
    cli.write_text('#!/bin/sh\nexec /usr/bin/python3 "'+str(Path('tests/terminal_ui.py').resolve())+'" --fixture "$@"\n')
    cli.chmod(0o700)
    profile=base/'config/fcitx5/profile';profile.parent.mkdir(parents=True)
    profile.write_text('[Groups/0]\nName=Default\nDefault Layout=us\nDefaultIM=pinyin\n\n[Groups/0/Items/0]\nName=keyboard-us\nLayout=\n\n[Groups/0/Items/1]\nName=pinyin\nLayout=\n\n[GroupOrder]\n0=Default\n')
    addon=profile.parent/'conf/xim.conf';addon.parent.mkdir()
    addon.write_text('UseOnTheSpot=True\n')
    env=dict(os.environ,HOME=str(base),XDG_CONFIG_HOME=str(base/'config'),XDG_DATA_HOME=str(base/'data'),CLAUDE_CONFIG_DIR=str(config),XMODIFIERS='@im=fcitx')
    with (base/'fcitx.log').open('w') as log:
        ime=sp.Popen(['fcitx5','-D','--disable=wayland,notificationitem,notifications'],env=env,stdout=log,stderr=log)
        gui=None
        try:
            time.sleep(6)
            gui=sp.Popen(['target/release/komugi-agent-workspace','--terminal','--project',str(project)],env=env)
            wait_for(lambda:(config/'events').exists())
            time.sleep(1)
            x=c.CDLL('libX11.so.6');t=c.CDLL('libXtst.so.6')
            x.XOpenDisplay.restype=c.c_void_p;d=c.c_void_p(x.XOpenDisplay(None))
            wid=int(sp.check_output(['xwininfo','-name','komugi agent workspace']).split(b'id: ')[1].split()[0],16)
            x.XResizeWindow(d,wid,1120,760);x.XSync(d,0);time.sleep(.3)
            x.XSetInputFocus(d,wid,2,0)
            def click(a,b):
                t.XTestFakeMotionEvent(d,0,a,b,0)
                for down in (1,0):t.XTestFakeButtonEvent(d,1,down,0)
                x.XSync(d,0);time.sleep(.2)
            def key(name):
                code=x.XKeysymToKeycode(d,x.XStringToKeysym(name.encode()))
                for down in (1,0):t.XTestFakeKeyEvent(d,code,down,0)
                x.XSync(d,0);time.sleep(.1)
            file=next(config.glob('projects/*/*.jsonl'))
            click(440,675)
            sp.run(['fcitx5-remote','-s','pinyin'],env=env,check=True)
            sp.run(['fcitx5-remote','-o'],env=env,check=True)
            time.sleep(.6)
            assert sp.check_output(['fcitx5-remote'],env=env).strip()==b'2'
            def input_bytes():
                return b''.join(bytes.fromhex(e['input']) for e in (json.loads(line) for line in (config/'events').read_text().splitlines()) if 'input' in e)
            before=input_bytes()
            for k in ['n','i','h','a','o']:key(k)
            time.sleep(.2)
            assert input_bytes()==before,'Preedit keys leaked into the PTY'
            key('space')
            sp.run(['fcitx5-remote','-c'],env=env,check=True)
            click(1068,732)
            messages=lambda:[json.loads(line).get('message',{}).get('content','') for line in file.read_text().splitlines()]
            wait_for(lambda:'你好' in messages())
            click(450,350)
            sp.run(['fcitx5-remote','-s','pinyin'],env=env,check=True)
            sp.run(['fcitx5-remote','-o'],env=env,check=True)
            time.sleep(.6)
            assert sp.check_output(['fcitx5-remote'],env=env).strip()==b'2'
            def input_bytes():
                return b''.join(bytes.fromhex(e['input']) for e in (json.loads(line) for line in (config/'events').read_text().splitlines()) if 'input' in e)
            before=input_bytes()
            for k in ['n','i','h','a','o']:key(k)
            time.sleep(.2)
            assert input_bytes()==before,'Preedit keys leaked into the PTY'
            key('space')
            sp.run(['fcitx5-remote','-c'],env=env,check=True)
            key('Return')
            wait_for(lambda:sum('你好' in json.loads(line).get('message',{}).get('content','') for line in file.read_text().splitlines())==2)
            assert all('nihao' not in m for m in messages()),messages()
            print('PASS real Fcitx5 pinyin IME commits 你好 through direct terminal and multiline compose')
        finally:
            sp.run(['xwd','-silent','-root','-out','target/ime.xwd'],check=True)
            sp.run(['ffmpeg','-loglevel','error','-y','-i','target/ime.xwd','target/ime.png'],check=True)
            Path('target/ime-fcitx.log').write_text((base/'fcitx.log').read_text())
            Path('target/ime-events.log').write_text((config/'events').read_text() if (config/'events').exists() else '')
            Path('target/ime-transcript.log').write_text(file.read_text() if 'file' in locals() else '')
            if gui:gui.terminate();gui.wait()
            ime.terminate();ime.wait()

if __name__=='__main__':
    with tempfile.TemporaryDirectory() as tmp:
        base=Path(tmp);auth=base/'auth';auth.touch()
        display=next(f':{i}' for i in range(97,200) if not Path(f'/tmp/.X11-unix/X{i}').exists())
        sp.run(['xauth','-f',auth,'add',display,'.',sp.check_output(['mcookie']).strip()],check=True)
        server=sp.Popen(['Xephyr',display,'-screen','1120x760','-auth',auth,'-nolisten','tcp','-no-host-grab'],stderr=sp.DEVNULL)
        try:
            time.sleep(.6);os.environ.update(DISPLAY=display,XAUTHORITY=str(auth))
            run(base)
        finally:server.terminate();server.wait()
