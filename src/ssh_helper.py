# Runs on the selected Linux host using its own Python 3 and Claude profile.
import os, sys, json, glob, shutil, stat
from pathlib import Path

def text(record):
    if record.get("type")!="user" or record.get("isMeta") or record.get("isSidechain"):return None
    value=record.get("message",{}).get("content")
    if isinstance(value,str):return value
    if isinstance(value,list):return "\n".join(p.get("text","") for p in value if p.get("type")=="text")

def main(req):
    path=os.path.realpath(os.path.expanduser(req.get("path") or "~"))
    if not os.path.isdir(path):raise ValueError("遠端資料夾不存在或無法存取")
    if req["action"]=="browse":
        dirs=[]
        with os.scandir(path) as items:
            for item in items:
                try:
                    if item.is_dir():dirs.append({"name":item.name,"path":item.path})
                except OSError:pass
        dirs.sort(key=lambda d:d["name"].casefold())
        return {"path":path,"parent":os.path.dirname(path),"dirs":dirs[:1000],"truncated":len(dirs)>1000}
    cli=shutil.which("claude")
    candidates=[os.path.expanduser("~/.local/bin/claude")]+sorted(glob.glob(os.path.expanduser("~/.nvm/versions/node/*/bin/claude")),reverse=True)
    if not cli:cli=next((f for f in candidates if os.path.isfile(f) and os.access(f,os.X_OK)),"")
    config=os.environ.get("CLAUDE_CONFIG_DIR",os.path.expanduser("~/.claude"))
    root=Path(config)/"projects"
    sessions=[]
    if root.is_dir():
        for folder in root.iterdir():
            if folder.is_symlink() or not folder.is_dir():continue
            for file in folder.glob("*.jsonl"):
                if file.is_symlink() or not file.is_file():continue
                import uuid
                try:uuid.UUID(file.stem)
                except ValueError:continue
                matched=False;title=None
                try:
                    with file.open("rb") as f:
                        # Ignore tool blobs and incomplete records. Only metadata is returned.
                        for _ in range(64):
                            line=f.readline(1024*1024+1)
                            if not line:break
                            if len(line)>1024*1024:
                                while line and not line.endswith(b"\n"):line=f.readline(1024*1024+1)
                                continue
                            try:r=json.loads(line)
                            except (ValueError,UnicodeError):continue
                            cwd=r.get("cwd")
                            if cwd:
                                if os.path.realpath(cwd)!=path:break
                                matched=True
                            t=text(r)
                            if t and title is None:title=t.strip().split("\n")[0][:120]
                            if matched and title is not None:break
                        if not matched:continue
                        f.seek(max(0,file.stat().st_size-16384))
                        for line in reversed(f.read(16384).splitlines()):
                            try:r=json.loads(line)
                            except (ValueError,UnicodeError):continue
                            if isinstance(r.get("customTitle"),str):
                                title=r["customTitle"][:120];break
                    sessions.append({"id":file.stem,"title":title or file.stem[:8],"modified":file.stat().st_mtime})
                except OSError:continue
    sessions.sort(key=lambda s:s["modified"],reverse=True)
    return {"path":path,"cli":cli,"sessions":sessions[:2000],"truncated":len(sessions)>2000}

try:
    result={"ok":True,"data":main(json.loads(sys.argv[1]))}
except Exception as e:
    result={"ok":False,"error":str(e)}
print("KOMUGI_SSH_JSON_V1")
print(json.dumps(result,ensure_ascii=True))
