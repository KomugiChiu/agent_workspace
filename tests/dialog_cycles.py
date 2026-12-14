"""Isolated GUI benchmark. A local control protocol fixture never executes a tool."""
import csv, ctypes as c, os, re, subprocess as sp, sys, tempfile, time
from pathlib import Path

def fixture():
    import json
    def emit(**data):
        print(json.dumps(data),flush=True)
    user=json.loads(input())
    assert user['type']=='user'
    for i in range(1,101):
        ident=f'request-{i:03}'
        emit(type='control_request',request_id=ident,request=dict(subtype='can_use_tool',tool_name='Write',
            input=dict(file_path='/tmp/test project_中文/approval.txt',content='confirmed')))
        reply=json.loads(input())['response']
        assert reply['request_id']==ident
        assert reply['response']['behavior']==('allow' if i%2==0 else 'deny')
        Path(f'ack{i}').touch()
        while not Path(f'next{i}').exists():time.sleep(.005)
    emit(type='result',subtype='success',is_error=False,result='100 decisions verified')
    Path('complete').touch()

def read(pid,cycle,phase):
    proc=Path(f'/proc/{pid}')
    smaps=(proc/'smaps_rollup').read_text()
    mem={k:int(v) for k,v in re.findall(r'^(\w+):\s+(\d+)',smaps,re.M)}
    files={}
    for line in (proc/'smaps').read_text().splitlines():
        if re.match(r'^[a-f0-9]+-',line):
            name=(line.split(maxsplit=5)+[''])[5] or '[anonymous]'
        elif line.startswith('Rss:'):
            files[name]=files.get(name,0)+int(line.split()[1])
    return [cycle,phase,mem['Rss'],mem['Pss'],mem['Private_Clean']+mem['Private_Dirty'],mem['Pss_Anon'],mem['Pss_File'],mem['Pss_Shmem'],sum(v for k,v in files.items() if '/fonts/' in k),files.get('[heap]',0),len(list((proc/'fd').iterdir()))],files

def wait_for(f):
    end=time.monotonic()+5
    while not f():
        assert time.monotonic()<end,'Timeout waiting for frame or acknowledgement'
        time.sleep(.005)

def exercise(base,out,env):
    x=c.CDLL('libX11.so.6')
    t=c.CDLL('libXtst.so.6')
    x.XOpenDisplay.restype=c.c_void_p
    x.XGetImage.restype=c.c_void_p
    d=c.c_void_p(x.XOpenDisplay(None))
    assert d.value
    target=base/'claude'
    target.write_text('#!/bin/sh\nexec python3 "'+str(Path(__file__).resolve())+'" --fixture\n')
    target.chmod(0o700)
    env.update(HOME=str(base),PATH=str(base)+':/usr/bin:/bin',SLINT_SCALE_FACTOR='1')
    gui=sp.Popen([os.environ.get('KOMUGI_TEST_EXE','target/release/komugi-agent-workspace'),'--project',str(base)],env=env)
    try:
        time.sleep(1)
        wid=int(sp.check_output(['xwininfo','-name','komugi agent workspace']).split(b'id: ')[1].split()[0],16)
        x.XSetInputFocus(d,wid,2,0)
        def pixel():
            image=c.c_void_p(x.XGetImage(d,wid,120,58,1,1,c.c_ulong(-1),2))
            assert image.value
            v=x.XGetPixel(image,0,0)
            x.XDestroyImage(image)
            return v
        def click(a,b):
            t.XTestFakeMotionEvent(d,0,a,b,0)
            for state in (1,0):t.XTestFakeButtonEvent(d,1,state,0)
            x.XSync(d,0)
        def capture(i,phase):
            row,files=read(gui.pid,i,phase)
            writer.writerow(row)
            if i in [0,1,10,50,100]:
                for k,v in files.items():maps.writerow([i,phase,k,v])
            f.flush()
        with out.with_suffix('.csv').open('w') as f,out.with_suffix('.maps.csv').open('w') as mf:
            writer=csv.writer(f);maps=csv.writer(mf)
            writer.writerow('cycle phase rss_kib pss_kib private_kib anon_kib file_kib shmem_kib font_rss_kib heap_rss_kib fds'.split())
            maps.writerow(['cycle','phase','mapping','rss_kib'])
            capture(0,'idle')
            original=pixel()
            click(480,660)
            time.sleep(.08)
            for key in [b'x',b'Return']:
                code=x.XKeysymToKeycode(d,x.XStringToKeysym(key))
                for state in (1,0):t.XTestFakeKeyEvent(d,code,state,0)
            x.XSync(d,0)
            for i in range(1,101):
                wait_for(lambda:pixel()!=original)
                time.sleep(.035)
                capture(i,'open')
                click(792 if i%2==0 else 660,571)
                wait_for(lambda:(base/f'ack{i}').exists() and pixel()==original)
                time.sleep(.035)
                capture(i,'closed')
                (base/f'next{i}').touch()
            wait_for(lambda:(base/'complete').exists())
            time.sleep(3)
            capture(100,'settled')
    finally:
        gui.terminate()
        gui.wait()

if __name__=='__main__':
    if sys.argv[1]=='--fixture':
        fixture()
        sys.exit()
    with tempfile.TemporaryDirectory() as tmp:
        base=Path(tmp)
        auth=base/'auth'
        auth.touch()
        display=next(f":{i}" for i in range(97,200) if not Path(f"/tmp/.X11-unix/X{i}").exists())
        sp.run(['xauth','-f',auth,'add',display,'.',sp.check_output(['mcookie']).strip()],check=True)
        server=sp.Popen(['Xephyr',display,'-screen','1120x760','-auth',auth,'-nolisten','tcp','-no-host-grab'],stderr=sp.DEVNULL)
        try:
            time.sleep(.8)
            assert server.poll() is None
            os.environ.update(DISPLAY=display,XAUTHORITY=str(auth))
            env={k:os.environ[k] for k in ('LANG','DISPLAY','XAUTHORITY')}
            exercise(base,Path(sys.argv[1]),env)
        finally:
            server.terminate();server.wait()
