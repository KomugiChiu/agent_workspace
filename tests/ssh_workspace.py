"""End-to-end SSH workspace test. AsyncSSH is a test-only localhost server.
Requires asyncssh, X11 tools from terminal_ui.py. Never accesses real SSH config.
"""
import asyncio,ctypes as c,errno,json,os,pty,signal,subprocess as sp,sys,tempfile,threading,time,uuid
from pathlib import Path
import asyncssh
from terminal_ui import wait_for

def run(base):
    remote_home=base/'remote';remote_home.mkdir()
    config=remote_home/'.claude';config.mkdir()
    project=remote_home/"! project ' 中文";project.mkdir()
    fixture=remote_home/'.local/bin/claude';fixture.parent.mkdir(parents=True)
    fixture.write_text('#!/bin/sh\nexec /usr/bin/python3 "'+str(Path('tests/terminal_ui.py').resolve())+'" --fixture "$@"\n')
    fixture.chmod(0o700)
    sid=str(uuid.uuid4())
    folder=config/'projects'/''.join(c if c.isascii() and c.isalnum() else '-' for c in str(project));folder.mkdir(parents=True)
    file=folder/(sid+'.jsonl')
    file.write_text(json.dumps(dict(type='user',cwd=str(project),sessionId=sid,message=dict(content='Remote saved session')))+'\n')
    host_key=asyncssh.generate_private_key('ssh-ed25519')
    identity=asyncssh.generate_private_key('ssh-ed25519')
    keyfile=base/'identity';keyfile.write_bytes(identity.export_private_key());keyfile.chmod(0o600)
    class Server(asyncssh.SSHServer):
        def begin_auth(self,username):return True
        def public_key_auth_supported(self):return True
        def validate_public_key(self,username,key):return username=='fixture' and key==identity.convert_to_public()
    errors=[];commands=[]
    async def handler(process):
        commands.append(process.command)
        env=dict(os.environ,HOME=str(remote_home),CLAUDE_CONFIG_DIR=str(config),PATH='/usr/bin:/bin',SHELL='/bin/sh')
        env['TERM']=process.term_type or 'xterm-256color'
        child=None;master=None
        tasks=[]
        try:
            if process.term_type:
                master,slave=pty.openpty()
                import fcntl,termios,struct
                cols,rows,*_=process.term_size
                fcntl.ioctl(slave,termios.TIOCSWINSZ,struct.pack('HHHH',rows or 30,cols or 80,0,0))
                child=await asyncio.create_subprocess_exec('/bin/sh','-c',process.command,env=env,stdin=slave,stdout=slave,stderr=slave,start_new_session=True)
                os.close(slave);os.set_blocking(master,False)
                async def output():
                    while True:
                        try:data=os.read(master,16384)
                        except BlockingIOError:await asyncio.sleep(.01);continue
                        except OSError as e:
                            if e.errno==errno.EIO:break
                            raise
                        if not data:break
                        process.stdout.write(data)
                async def input_():
                    while True:
                        data=await process.stdin.read(16384)
                        if not data:
                            if child.returncode is None:child.terminate()
                            return
                        os.write(master,data)
                tasks=[asyncio.create_task(output()),asyncio.create_task(input_())]
                status=await child.wait()
                await tasks[0]
            else:
                child=await asyncio.create_subprocess_exec('/bin/sh','-c',process.command,env=env,stdin=asyncio.subprocess.DEVNULL,stdout=asyncio.subprocess.PIPE,stderr=asyncio.subprocess.PIPE)
                stdout,stderr=await child.communicate()
                process.stdout.write(stdout);process.stderr.write(stderr);status=child.returncode
            process.exit(status)
        except (asyncssh.BreakReceived,asyncssh.TerminalSizeChanged):
            pass
        except Exception as e:
            errors.append(repr(e))
        finally:
            for task in tasks:task.cancel()
            if child and child.returncode is None:child.kill();await child.wait()
            if master is not None:os.close(master)
    loop=asyncio.new_event_loop()
    ready=threading.Event();port=[]
    def serve():
        asyncio.set_event_loop(loop)
        server=loop.run_until_complete(asyncssh.create_server(Server,'127.0.0.1',0,server_host_keys=[host_key],process_factory=handler,encoding=None))
        port.append(server.get_port());ready.set();loop.run_forever()
        server.close();loop.run_until_complete(server.wait_closed())
        pending=asyncio.all_tasks(loop)
        for task in pending:task.cancel()
        loop.run_until_complete(asyncio.gather(*pending,return_exceptions=True))
        loop.close()
    thread=threading.Thread(target=serve,daemon=True);thread.start();assert ready.wait(3)
    known=base/'known_hosts';known.write_bytes(f'[127.0.0.1]:{port[0]} '.encode()+host_key.export_public_key())
    ssh_config=base/'ssh_config'
    ssh_config.write_text(f'Host oaalnx40\n HostName 127.0.0.1\n Port {port[0]}\n User fixture\n IdentityFile {keyfile}\n IdentitiesOnly yes\n UserKnownHostsFile {known}\n')
    local_home=base/'local';local_home.mkdir()
    appdata=base/'appdata'
    env=dict(os.environ,HOME=str(local_home),XDG_DATA_HOME=str(appdata),KOMUGI_SSH_CONFIG=str(ssh_config))
    notification_log=base/'notifications'
    if os.environ.get('KOMUGI_TEST_NOTIFICATIONS'):
        sink=local_home/'.local/bin/notify-send';sink.parent.mkdir(parents=True)
        sink.write_text("#!/usr/bin/python3\nimport json,sys\nwith open("+repr(str(notification_log))+", 'a') as f:f.write(json.dumps(sys.argv[1:])+'\\n')\n")
        sink.chmod(0o700);env['PATH']=str(sink.parent)+os.pathsep+env['PATH']
        prefs=appdata/'nvt-agents/settings.json';prefs.parent.mkdir(parents=True)
        prefs.write_text(json.dumps(dict(notify_background=False)))

    gui=sp.Popen(['target/release/komugi-agent-workspace','--terminal'],env=env)
    x=c.CDLL('libX11.so.6');t=c.CDLL('libXtst.so.6')
    x.XOpenDisplay.restype=c.c_void_p;d=c.c_void_p(x.XOpenDisplay(None))
    try:
        time.sleep(1)
        wid=int(sp.check_output(['xwininfo','-name','komugi agent workspace']).split(b'id: ')[1].split()[0],16)
        x.XSetInputFocus(d,wid,2,0)
        def click(a,b):
            t.XTestFakeMotionEvent(d,0,int(a),int(b),0)
            for down in (1,0):t.XTestFakeButtonEvent(d,1,down,0)
            x.XSync(d,0);time.sleep(.12)
        def key(*seq):
            codes=[x.XKeysymToKeycode(d,x.XStringToKeysym(k.encode())) for k in seq]
            for code in codes:t.XTestFakeKeyEvent(d,code,1,0)
            for code in reversed(codes):t.XTestFakeKeyEvent(d,code,0,0)
            x.XSync(d,0);time.sleep(.035)
        def snap(name):
            path=Path('target')/('ssh-'+name+'.xwd')
            sp.run(['xwd','-silent','-root','-out',path],check=True)
            sp.run(['ffmpeg','-loglevel','error','-y','-i',path,path.with_suffix('.png')],check=True)
        if os.environ.get('KOMUGI_TEST_MOUNTED'):
            # Same directory is shared with the fixture Linux host, analogous to a mapped drive.
            click(230,37)
            time.sleep(.2)
            info=sp.check_output(['xwininfo','-id',str(wid)]).decode()
            height=int(info.split('Height: ')[1].split()[0])
            click(450,height/2+163) # settings -> Session sources
            time.sleep(.3)
            snap('mounted-dialog')
            info=sp.check_output(['xwininfo','-id',str(wid)]).decode()
            height=int(info.split('Height: ')[1].split()[0])
            bottom=(height+min(620,height-44))/2
            click(450,bottom-291);key('Control_L','a')
            for k in str(config/'projects'):key({'/':'slash','.':'period'}.get(k,k))
            click(450,bottom-214);key('Control_L','a')
            for k in ['s','s','h','space',*'oaalnx40']:key(k)
            original=file.read_bytes()
            click(837,bottom-40)
            store=appdata/'nvt-agents/session-sources.json'
            time.sleep(.5);snap('mounted-saved')
            wait_for(store.exists)
            assert commands==[],commands # Listing must not require SSH or remote Python.
            assert file.read_bytes()==original # Discovery is read-only.
            snap('mounted-projects')
            click(765,bottom-40) # close sources
            click(707,height/2+163) # cancel settings
            x.XResizeWindow(d,wid,1120,760);x.XSync(d,0);time.sleep(.2)
            click(120,271) # session found from the mapped directory -> remote resume
        else:
            click(162,143)
            snap('dialog')
            click(430,188);key('Control_L','a')
            for k in ['s','s','h','space',*'oaalnx40']:key(k)
            click(837,265) # Browse ~ using ssh alias from isolated config
            time.sleep(1.1);snap('browse')
            click(420,347) # first directory after ..
            time.sleep(1.0);snap('project')
            click(804,644)
        wait_for(lambda:(config/'events').exists())
        events=lambda:[json.loads(l)for l in (config/'events').read_text().splitlines()]
        first=next(e for e in events()if 'start'in e)
        assert first['id']==sid and first['start'][0]=='--resume',first
        snap('terminal')
        click(450,350)
        for k in ['slash',*'usage','Return']:key(k)
        wait_for(lambda:'/usage' in file.read_text())
        snap('usage')
        if os.environ.get('KOMUGI_TEST_NOTIFICATIONS'):
            for signum,title in [(signal.SIGUSR1,'回應完成'),(signal.SIGUSR2,'等待權限確認')]:
                os.kill(first['pid'],signum)
                wait_for(lambda:notification_log.exists() and any(title in json.loads(l)[-2] for l in notification_log.read_text().splitlines()))
            print('PASS remote Stop and permission events over SSH PTY, local notification dispatch')

        store=appdata/'nvt-agents/remote-projects.json'
        data=json.loads(store.read_text())
        assert data[0]['host']=='oaalnx40' and data[0]['path']==str(project)
        # Current terminal can be closed without deleting the remote transcript.
        content=file.read_bytes();click(397,89);time.sleep(.4)
        assert file.read_bytes()==content
        click(900,119)
        wait_for(lambda:len([e for e in events()if 'start'in e])==2)
        assert [e for e in events()if 'start'in e][1]['id']==sid
        snap('resumed')
        if os.environ.get('KOMUGI_TEST_MOUNTED'):
            # Configured source is automatically discovered after restart, without SSH metadata.
            gui.terminate();gui.wait();time.sleep(.3)
            gui=sp.Popen(['target/release/komugi-agent-workspace','--terminal'],env=env)
            time.sleep(1.2)
            wid=int(sp.check_output(['xwininfo','-name','komugi agent workspace']).split(b'id: ')[1].split()[0],16)
            x.XSetInputFocus(d,wid,2,0);x.XResizeWindow(d,wid,1120,760);x.XSync(d,0)
            click(120,231) # persisted Project starts collapsed
            wait_for(lambda:len([e for e in events()if 'start'in e])==3)
            assert [e for e in events()if 'start'in e][-1]['id']==sid
            assert all('python3 -c' not in cmd for cmd in commands),commands
            assert json.loads((appdata/'nvt-agents/session-sources.json').read_text())[0]['root']==str(config/'projects')
            print('PASS mapped session source, no SSH metadata calls, Linux cwd mapping, remote resume same ID, read-only discovery')
        print('PASS real SSH client, trusted host key, alias command, remote folder browser, existing Linux session, remote interactive resume, input, close and resume same ID')
    finally:
        gui.terminate();gui.wait()
        loop.call_soon_threadsafe(loop.stop);thread.join(3)
        assert not errors,errors

if __name__=='__main__':
    with tempfile.TemporaryDirectory()as tmp:
        base=Path(tmp);auth=base/'auth';auth.touch()
        display=next(f':{i}'for i in range(97,200)if not Path(f'/tmp/.X11-unix/X{i}').exists())
        sp.run(['xauth','-f',auth,'add',display,'.',sp.check_output(['mcookie']).strip()],check=True)
        xephyr=sp.Popen(['Xephyr',display,'-screen','1120x760','-auth',auth,'-nolisten','tcp','-no-host-grab'],stderr=sp.DEVNULL)
        try:
            time.sleep(.6);os.environ.update(DISPLAY=display,XAUTHORITY=str(auth))
            run(base)
        finally:xephyr.terminate();xephyr.wait()
