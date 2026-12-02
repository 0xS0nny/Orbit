#!/usr/bin/env python3
# Orbit: a model's weights from the Hugging Face Hub into a folder on a storage box, at the
# revision Vade pins, the same files `vade pull` takes. A file that is there already and checks
# out is kept; a cut download goes on where it stopped (curl -C -); every file is checked after:
# its size, and the SHA-256 the Hub lists for large files. Progress: "X.X GB of Y.Y GB" lines.
#   hf-pull.py ORG/NAME REVISION FOLDER
import hashlib
import json
import os
import subprocess
import sys
import threading
import time
import urllib.request

repo, rev, dest = sys.argv[1], sys.argv[2], sys.argv[3]
token = os.environ.get("HF_TOKEN") or next((open(p).read().strip() for p in [os.path.expanduser("~/.hf/token"), os.path.expanduser("~/.cache/huggingface/token")] if os.path.isfile(p)), "")
auth = {"Authorization": f"Bearer {token}"} if token else {}


def wanted(path):
    # What `vade pull` takes without --include: the weights and their index, every JSON config,
    # the tokenizer, the chat template, the README and the licence.
    name = os.path.basename(path).lower()
    return (name.endswith(".safetensors") or name.endswith(".json") or name.startswith("tokenizer") or name.endswith(".tiktoken")
            or name in ("vocab.txt", "merges.txt", "spiece.model") or name.endswith(".jinja") or name.startswith("readme") or name.startswith("license"))


req = urllib.request.Request(f"https://huggingface.co/api/models/{repo}/tree/{rev}?recursive=1", headers=auth)
files = [f for f in json.load(urllib.request.urlopen(req, timeout=60)) if f.get("type") == "file" and wanted(f["path"])]
total = sum(f.get("size", 0) for f in files)
print(f"{repo} at {rev[:12]}: {len(files)} files, {total / 1e9:.1f} GB, into {dest}", flush=True)
os.makedirs(dest, exist_ok=True)


def have():
    return sum(os.path.getsize(os.path.join(dest, f["path"])) for f in files if os.path.exists(os.path.join(dest, f["path"])))


done = threading.Event()


def tell():
    while not done.wait(10):
        print(f"{have() / 1e9:.1f} GB of {total / 1e9:.1f} GB", flush=True)


threading.Thread(target=tell, daemon=True).start()


def sha256(p):
    h = hashlib.sha256()
    with open(p, "rb") as f:
        for b in iter(lambda: f.read(1 << 22), b""):
            h.update(b)
    return h.hexdigest()


bad = []
for f in files:
    p, size, sha = os.path.join(dest, f["path"]), f.get("size", 0), (f.get("lfs") or {}).get("oid")
    os.makedirs(os.path.dirname(p), exist_ok=True)
    if os.path.exists(p) and os.path.getsize(p) == size and (not sha or sha256(p) == sha):
        continue
    if os.path.exists(p) and os.path.getsize(p) >= size:
        os.remove(p)
    url = f"https://huggingface.co/{repo}/resolve/{rev}/{f['path']}"
    cmd = ["curl", "-fsSL", "--retry", "5", "-C", "-", "-o", p, url] + sum((["-H", f"{k}: {v}"] for k, v in auth.items()), [])
    if subprocess.call(cmd) != 0 or os.path.getsize(p) != size or (sha and sha256(p) != sha):
        bad.append(f["path"])
        print(f"not right: {f['path']}", flush=True)
done.set()
print(f"{have() / 1e9:.1f} GB of {total / 1e9:.1f} GB", flush=True)
if bad:
    print(f"{len(bad)} files did not check out; run it again to fetch them anew.", flush=True)
    sys.exit(1)
print("Every file is there and checks out.", flush=True)
