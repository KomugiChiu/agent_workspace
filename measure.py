"""Measure only the release process. Run from the repository root on Linux/X11."""
from pathlib import Path
import os
import statistics
import subprocess
import time


def sample(pid):
    proc = Path(f"/proc/{pid}")
    data = {}
    for line in (proc / "smaps_rollup").read_text().splitlines()[1:]:
        key, value, *_ = line.split()
        data[key.rstrip(":")] = int(value)
    hwm = next(int(line.split()[1]) for line in (proc / "status").read_text().splitlines()
               if line.startswith("VmHWM:"))
    return (data["Rss"], data["Pss"], data["Private_Clean"] + data["Private_Dirty"],
            data["Pss_Anon"], hwm)


if __name__ == "__main__":
    print("scenario,run,rss_mib,pss_mib,private_mib,pss_anon_mib,peak_rss_mib", flush=True)
    for run in range(1, 4):
        for case, flags in [("empty", ["--empty"]), ("chat", ["--demo"]), ("long", ["--long"])]:
            proc = subprocess.Popen(["target/release/komugi-agent-workspace", *flags],
                                    env=dict(os.environ, SLINT_SCALE_FACTOR="1"))
            try:
                time.sleep(3)
                values = []
                for _ in range(10):
                    if proc.poll() is not None:
                        raise RuntimeError(f"App exited: {proc.returncode}")
                    values.append(sample(proc.pid))
                    time.sleep(.15)
                result = [statistics.median(col)/1024 for col in zip(*values)]
                result[-1] = max(row[-1] for row in values)/1024
                print(case, run, *(f"{v:.2f}" for v in result), sep=",", flush=True)
            finally:
                proc.terminate()
                proc.wait()
