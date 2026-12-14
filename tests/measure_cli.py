"""Linux/X11 integration test. Send keystrokes exclusively on a private nested display."""
import sys, ctypes as c, subprocess as sp, os,time,statistics,tempfile
from pathlib import Path
sys.path.insert(0,str(Path(__file__).resolve().parents[1]))
from measure import sample
from local_model import setup

def take(pid):
    return tuple(x/1024 for x in sample(pid))

def summary(label,rows):
    data=[statistics.median(col) for col in zip(*rows)]
    data[-1]=max(r[-1] for r in rows)
    print(label,len(rows),*(f'{v:.2f}' for v in data),sep=',',flush=True)

def run(base,n):
    server,env,project=setup(base)
    file,=Path(base).glob('.claude/projects/*/*.jsonl')
    picker=os.environ.get('KOMUGI_PICK_TEST')=='1'
    gui=sp.Popen(['target/release/komugi-agent-workspace']+([] if picker else ['--project',str(project)]),env=env)
    try:
        time.sleep(1.3)
        wid=int(sp.check_output(["xwininfo","-name","komugi agent workspace"]).split(b"id: ")[1].split()[0],16)
        x.XSetInputFocus(d,wid,2,0)
        def wait(sec=.08):
            x.XSync(d,0)
            time.sleep(sec)
        def snap(name):
            if n==1:
                target=Path('target')/('integration-'+name+'.xwd')
                sp.run(['xwd','-root','-silent','-out',target],check=True)
                sp.run(['ffmpeg','-loglevel','error','-y','-i',target,target.with_suffix('.png')],check=True)
        if picker:
            alias=Path(base)/'pick'
            alias.symlink_to(project)
            t.XTestFakeMotionEvent(d,0,85,143,0)
            t.XTestFakeButtonEvent(d,1,1,0)
            t.XTestFakeButtonEvent(d,1,0,0)
            wait(1.4)
            tree=sp.check_output(['xwininfo','-root','-tree']).decode()
            import re
            dialog=re.search(r'(0x[0-9a-f]+) "選擇信任',tree)
            assert dialog,tree
            x.XSetInputFocus(d,int(dialog[1],16),2,0)
            def key(*seq):
                codes=[x.XKeysymToKeycode(d,x.XStringToKeysym(k.encode())) for k in seq]
                for code in codes:t.XTestFakeKeyEvent(d,code,1,0)
                for code in reversed(codes):t.XTestFakeKeyEvent(d,code,0,0)
            key('Control_L','l')
            wait(.2)
            key('Control_L','a')
            for ch in str(alias):
                if ch=='_':key('Shift_L','minus')
                else:key('slash' if ch=='/' else ch)
            wait(.35)
            key("Return")
            wait(.8)
            db=Path(base)/'.local/share/nvt-agents/projects.json'
            if not db.exists():
                key("Return")
                wait(.7)
            snap("picker")
            assert db.exists() and str(project) in db.read_text()
            x.XSetInputFocus(d,wid,2,0)
        snap('history')
        rows=[]
        for _ in range(10):
            rows.append(take(gui.pid))
            wait(.1)
        summary('gui_idle',rows)
        def click(a,b):
            t.XTestFakeMotionEvent(d,0,a,b,0)
            t.XTestFakeButtonEvent(d,1,1,0)
            t.XTestFakeButtonEvent(d,1,0,0)
            wait()
        def type_keys(seq):
            for k in seq:
                code=x.XKeysymToKeycode(d,x.XStringToKeysym(k.encode()))
                for down in (1,0):t.XTestFakeKeyEvent(d,code,down,0)
            wait()
        def children_of_gui():
            children=set()
            for task in Path(f'/proc/{gui.pid}/task').glob('*/children'):
                try:children.update(task.read_text().split())
                except FileNotFoundError:pass
            return children
        def frame():
            return sp.check_output(['xwd','-root','-silent'])
        if os.environ.get('KOMUGI_LIVE_TEST'):
            # Do not click Refresh. Wait for the Terminal process to append.
            click(470,658)
            type_keys('draft')
            def region():
                import hashlib
                buf=frame()[-1120*760*4:]
                return hashlib.sha256(buf[1120*4*238:1120*4*374]).digest()
            before=region()
            external=sp.Popen(['claude','-p','--resume',file.stem,'komugiterminal'],cwd=project,env=env,stdout=sp.PIPE,text=True)
            samples=[];external_samples=[]
            for _ in range(150):
                if external.poll() is not None:break
                if "terminal-ok" in server.answers:
                    try:
                        row=take(external.pid)
                        samples.append(take(gui.pid));external_samples.append(row)
                    except (OSError,KeyError,StopIteration):pass
                wait(.1)
            summary('gui_monitor',samples)
            summary('terminal_cli',external_samples)
            result=external.communicate(timeout=5)[0]
            assert 'terminal-ok' in result,result
            wait(.55)
            snap('terminal')
            assert region()!=before,"No screen update"
            assert 'terminal-ok' in file.read_text()
            type_keys(['BackSpace']*5)
            for action,button in [('deny',660),('allow',792)]:
                click(470,658)
                type_keys([*'komugiwrite','Return'])
                wait(1.7)
                snap(action)
                children=children_of_gui()
                assert len(children)==1 and not server.target.exists(),(children,action)
                child=next(iter(children))
                samples=[];child_samples=[]
                for _ in range(8):
                    samples.append(take(gui.pid))
                    child_samples.append(take(child))
                    wait(.1)
                summary('gui_permission_'+action,samples)
                summary('cli_permission_'+action,child_samples)
                click(button,571)
                for _ in range(60):
                    if not children_of_gui():break
                    wait(.1)
                wait(.35)
                snap('after-'+action)
                assert not children_of_gui() and server.target.exists()==(action=='allow'),action
            assert server.target.read_text()=='confirmed'
            assert server.decisions==[False,True],server.decisions
            summary('gui_after_permission',[take(gui.pid)])
            # Opening a second session from the terminal should add a sidebar row.
            def sidebar():
                buf=frame()[-1120*760*4:]
                return b"".join(buf[(y*1120+15)*4:(y*1120+236)*4] for y in range(262,346))
            old=sidebar()
            sp.run(['claude','-p','komugiseed second'],cwd=project,env=env,timeout=15,check=True,stdout=sp.DEVNULL)
            wait(.5)
            snap("new-session")
            assert sidebar()!=old
            assert len(list(file.parent.glob("*.jsonl")))==2
            return
        click(470,658)
        type_keys([*'komugifollow','Return'])
        wait(.02)
        gui_rows=[]; cli_rows=[];active=[];start=time.monotonic()
        while time.monotonic()-start<18:
            children=children_of_gui()
            if cli_rows and not children:break
            for pid in children:
                try:
                    if 'claude' not in Path(f'/proc/{pid}/comm').read_text():continue
                    v=take(pid)
                    cli_rows.append(v)
                    if 'resume-ok' in server.answers:active.append(v)
                    gui_rows.append(take(gui.pid))
                except (OSError,StopIteration,KeyError):pass
            time.sleep(.1)
        wait(.5)
        snap('reply')
        assert 'resume-ok' in server.answers,(server.answers,len(cli_rows))
        assert 'resume-ok' in file.read_text() and len(list(Path(base).glob('.claude/projects/*/*.jsonl')))==1
        assert all("sonnet-4-6" in m for m in server.models),server.models
        assert cli_rows and active and not children
        summary('gui_running',gui_rows)
        summary('cli_lifetime',cli_rows)
        summary('cli_stream',active)
        summary('gui_after',[take(gui.pid)])
    finally:
        gui.terminate();gui.wait();server.shutdown();server.server_close()

if __name__=='__main__':
    with tempfile.TemporaryDirectory() as tmp:
        auth=Path(tmp)/'auth'
        auth.touch()
        display=next(f":{i}" for i in range(97,200) if not Path(f"/tmp/.X11-unix/X{i}").exists())
        sp.run(['xauth','-f',auth,'add',display,'.',sp.check_output(['mcookie']).strip()],check=True)
        server=sp.Popen(['Xephyr',display,'-screen','1120x760','-auth',auth,'-nolisten','tcp','-no-host-grab'],stderr=sp.DEVNULL)
        try:
            time.sleep(1)
            assert server.poll() is None
            os.environ.update(DISPLAY=display,XAUTHORITY=str(auth))
            x=c.CDLL("libX11.so.6")
            t=c.CDLL("libXtst.so.6")
            x.XOpenDisplay.restype=c.c_void_p
            d=c.c_void_p(x.XOpenDisplay(None))
            assert d.value
            print("phase,samples,rss_mib,pss_mib,private_mib,pss_anon_mib,peak_rss_mib")
            for n in range(1,int(sys.argv[1] if len(sys.argv)>1 else 3)+1):
                with tempfile.TemporaryDirectory() as base:run(base,n)
        finally:
            server.terminate();server.wait()
