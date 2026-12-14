"""Loopback-only Messages API fixture. Never uses the user's CLI profile."""
import http.server, json, os, threading, time, subprocess, tempfile
from pathlib import Path

class Model(http.server.BaseHTTPRequestHandler):
    def log_message(self,*args): pass
    def do_GET(self):
        self.send_error(404)
    def do_POST(self):
        raw=self.rfile.read(int(self.headers.get("Content-Length",0)))
        if not self.path.startswith("/v1/messages") or "count_tokens" in self.path:
            self.send_error(404)
            return
        req=json.loads(raw)
        messages=json.dumps(req['messages'])
        if "komugiseed" not in messages and "komugifollow" not in messages:
            self.send_error(400)
            return
        follow="komugifollow" in messages
        ok="komugiseed" in messages and "seed-answer" in messages
        answer=("resume-ok" if ok else "missing-history") if follow else "seed-answer"
        last=json.dumps(req['messages'][-1])
        if "komugiterminal" in last:
            answer="terminal-ok"
        if "tool_result" in last:
            self.server.decisions.append(self.server.target.exists())
            answer="write-ok" if self.server.target.exists() else "write-declined"
        self.server.answers.append(answer)
        self.server.models.append(req['model'])
        msg=dict(id="msg_1234567890"+str(len(self.server.answers)),type="message",role="assistant",model=req['model'],content=[],stop_reason=None,stop_sequence=None,usage=dict(input_tokens=12,output_tokens=1))
        self.send_response(200)
        self.send_header("Content-Type","text/event-stream")
        self.end_headers()
        def emit(kind,**kw):
            self.wfile.write(f"event: {kind}\ndata: {json.dumps(dict(type=kind,**kw))}\n\n".encode())
            self.wfile.flush()
        emit("message_start",message=msg)
        if "komugiwrite" in last and "tool_result" not in last:
            emit("content_block_start",index=0,content_block=dict(type="tool_use",id="toolu_komugitest"+str(len(self.server.answers)),name="Write",input={}))
            emit("content_block_delta",index=0,delta=dict(type="input_json_delta",partial_json=json.dumps(dict(file_path=str(self.server.target),content="confirmed"))))
            emit("content_block_stop",index=0)
            emit("message_delta",delta=dict(stop_reason="tool_use",stop_sequence=None),usage=dict(output_tokens=5))
            emit("message_stop")
            return
        emit("content_block_start",index=0,content_block=dict(type="text",text=""))
        for text in (answer[:3],answer[3:]):
            emit("content_block_delta",index=0,delta=dict(type="text_delta",text=text))
            if follow or answer=="terminal-ok":time.sleep(1.5)
        emit("content_block_stop",index=0)
        emit("message_delta",delta=dict(stop_reason="end_turn",stop_sequence=None),usage=dict(output_tokens=5))
        emit("message_stop")

def setup(base):
    base=Path(base)
    project=base/'test project_中文'
    project.mkdir()
    server=http.server.ThreadingHTTPServer(('127.0.0.1',0),Model)
    server.target=project/"approval.txt"
    server.decisions=[]
    server.answers=[]
    server.models=[]
    threading.Thread(target=server.serve_forever,daemon=True).start()
    env={k:v for k,v in os.environ.items() if k in ('PATH','DISPLAY','XAUTHORITY','LANG','LD_LIBRARY_PATH')}
    env.update(HOME=str(base),CLAUDE_CONFIG_DIR=str(base/'.claude'),ANTHROPIC_BASE_URL=f'http://127.0.0.1:{server.server_port}',ANTHROPIC_API_KEY='local-fixture',CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC='1',SLINT_SCALE_FACTOR='1')
    config=base/'.claude'
    config.mkdir()
    (config/'settings.json').write_text(json.dumps({'model':'claude-sonnet-4-6'}))
    result=subprocess.run(['claude','-p','--output-format','stream-json','--verbose','--include-partial-messages'],input="komugiseed",cwd=project,env=env,capture_output=True,text=True,timeout=40)
    if result.returncode or 'seed-answer' not in server.answers:
        raise Exception((result.stderr[-400:],result.stdout[-700:]))
    return server,env,project

if __name__=='__main__':
    with tempfile.TemporaryDirectory() as base:
        server,env,p=setup(base)
        for f in Path(base).glob('.claude/projects/*/*.jsonl'):
            print(f, f.read_text()[-1400:])
