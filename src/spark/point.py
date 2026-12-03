# Orbit: points Vade's controller setup at a model its start cannot point it at, as Vade's guide
# says (INSTALL.md, "GLM 5.3 Flash on two Sparks": set model_revision and each machine's
# model_path). Run on the head:  point.py plan|start MODEL REPO REVISION SSH,SSH,...
# The setup used is the one for exactly these Sparks: the current one, else one Vade kept
# (config.before*), else one written in vade setup's own format from ORBIT_POINT_SPEC.
# plan: writes ~/.orbit-app/vade-plan.conf and changes nothing else.
# start: puts the pointed setup in place; the old one stays beside it as config.before-orbit-<time>.
import glob, json, os, subprocess, sys, time

mode, name, repo, rev, sparks = sys.argv[1:6]
want = set(sparks.split(","))
folder = "~/models/" + repo
try:
    path = json.loads(subprocess.run(["vade", "config", "--json"], capture_output=True, text=True, timeout=60).stdout or "{}").get("path")
except Exception:
    path = None
cfg = path or os.path.join(os.environ.get("XDG_CONFIG_HOME", os.path.expanduser("~/.config")), "vade", "config")


def read(p):
    try:
        with open(p) as f:
            return f.read()
    except OSError:
        return None


def sshes(text):
    return {l.split("=", 1)[1].strip() for l in text.splitlines() if l.strip().startswith("ssh") and "=" in l and l.split("=", 1)[0].strip() == "ssh"}


base, came = None, ""
kept = sorted(glob.glob(os.path.join(os.path.dirname(cfg), "config.before*")), key=os.path.getmtime, reverse=True)
for p in [cfg] + kept:
    t = read(p)
    if t and sshes(t) == want:
        base, came = t, ("the current setup" if p == cfg else "a setup Vade kept (" + os.path.basename(p) + ")")
        break
if base is None:
    spec = json.loads(os.environ.get("ORBIT_POINT_SPEC") or "{}")
    if not spec.get("machines"):
        print("Vade has no setup for these Sparks, and the cables between them are not known to write one. Open Setup, Cables once, then try again.")
        sys.exit(1)
    cur = read(cfg) or ""
    keep = [l for l in cur.splitlines() if l.split("=", 1)[0].strip() in ("source", "stage_dir", "state_dir")]
    lines = ["# Written by Orbit in vade setup's format, for these Sparks.", "[global]"] + keep + ["model = -", "model_repo = -", "model_revision = -", ""]
    for m in spec["machines"]:
        lines += ["[machine %s]" % m["name"], "ssh = %s" % m["ssh"], "model_path = -"] + ["fabric.%s = %s" % (p, ip) for p, ip in m["fabric"].items()] + [""]
    n = len(spec["machines"])
    # Copies (vade up --replicas N) need no set and no cables: Vade's guide, "Serve many chats with replicas".
    if not spec.get("replicas"):
        lines += ["[group set-%d-1]" % n, "hosts = " + ",".join(spec["hosts"]), "local_port = 18080", "layout = layout-%d" % n]
    base, came = "\n".join(lines) + "\n", "a new setup in Vade's format"

out, section, seen = [], None, set()
for l in base.splitlines():
    s = l.strip()
    if s.startswith("["):
        section = s
    key = s.split("=", 1)[0].strip() if "=" in s else ""
    if section == "[global]" and key in ("model", "model_repo", "model_revision"):
        l = "%s = %s" % (key, {"model": name, "model_repo": repo, "model_revision": rev}[key])
        seen.add(key)
    elif key == "model_path":
        l = "model_path = " + folder
    out.append(l)
missing = [k for k in ("model", "model_repo", "model_revision") if k not in seen]
if missing:
    at = out.index("[global]") + 1 if "[global]" in out else 0
    out[at:at] = ["%s = %s" % (k, {"model": name, "model_repo": repo, "model_revision": rev}[k]) for k in missing]
new = "\n".join(out) + "\n"

if mode == "plan":
    dest = os.path.expanduser("~/.orbit-app/vade-plan.conf")
    os.makedirs(os.path.dirname(dest), exist_ok=True)
    with open(dest, "w") as f:
        f.write(new)
    os.chmod(dest, 0o600)
    print("Asking Vade's plan for %s with %s, pointed at it (your setup is not changed yet)." % (name, came))
else:
    if read(cfg) != new:
        os.makedirs(os.path.dirname(cfg), exist_ok=True)
        if os.path.exists(cfg):
            old = cfg + ".before-orbit-" + time.strftime("%Y%m%d-%H%M%S")
            with open(old, "w") as f:
                f.write(read(cfg))
            os.chmod(old, 0o600)
            print("Vade's setup was kept as " + old)
        tmp = cfg + ".orbit-new"
        with open(tmp, "w") as f:
            f.write(new)
        os.chmod(tmp, 0o600)
        os.replace(tmp, cfg)
    print("Vade's setup now points at %s on %s (from %s), as its guide says." % (name, ", ".join(sorted(want)), came))
