"""Fail-closed validation of a reconciled, isolated framework lock.
Checks package identities, not the safety of compiled dependency code.
"""
import hashlib
import json
import re
import subprocess
import sys
import tomllib
from pathlib import Path

LOCK = "59627ed2ab92aacc69850d76937115f0e3fb069b"
MANIFEST = "4989920877145425d699183273b15622b619e4ed"
REGISTRY = "registry+https://github.com/rust-lang/crates.io-index"
ROOT = ("rust-glass", "0.4.0", None, None)

def packages(doc):
    if doc.get("version") != 4 or set(doc) != {"version", "package"} or not isinstance(doc["package"], list):
        raise ValueError("expected Cargo.lock v4 with package records only")
    result = {}
    identities = set()
    roots = []
    for p in doc["package"]:
        n, v, s, c = (p.get(k) for k in ("name", "version", "source", "checksum"))
        if not isinstance(n, str) or not isinstance(v, str):
            raise ValueError("invalid package identity")
        t = (n, v, s, c)
        if t[:3] in identities:
            raise ValueError("duplicate package identity")
        identities.add(t[:3])
        if s is None:
            if t != ROOT:
                raise ValueError("unexpected local package")
            roots.append(t)
        elif s != REGISTRY or not isinstance(c, str) or not re.fullmatch(r"[0-9a-f]{64}", c):
            raise ValueError(f"unexpected registry or checksum for {n} {v}")
        if re.match(r"^(rustify|librespot|spotify)", n, re.IGNORECASE):
            raise ValueError(f"non-framework package: {n}")
        deps = p.get("dependencies", [])
        if not isinstance(deps, list) or not all(isinstance(d, str) for d in deps):
            raise ValueError("unrecognized dependencies record")
        result[t] = tuple(sorted(deps))
    if roots != [ROOT]:
        raise ValueError("expected exactly one local standalone root")
    return result

def compare(seed_doc, candidate_doc):
    old, new = packages(seed_doc), packages(candidate_doc)
    if len(old) != 348:
        raise ValueError(f"seed package count differs: {len(old)}")
    added = sorted(set(new)-set(old),key=repr)
    removed = sorted(set(old)-set(new),key=repr)
    edges = [(t,old[t],new[t]) for t in sorted(set(old)&set(new),key=repr) if old[t]!=new[t]]
    return {"seed_count":len(old), "resolved_count":len(new), "added_or_changed":added,
            "removed":removed, "dependency_edge_changes":edges}

def git(*args):
    return subprocess.check_output(["git", *args])

def parse(blob):
    return tomllib.loads(blob.decode("utf-8"))

def main():
    if len(sys.argv) != 2 or sys.argv[1] not in {"pre", "post"}:
        raise SystemExit("usage: qa_validate_lock.py pre|post")
    if git("rev-parse","HEAD:Cargo.lock").decode().strip() != LOCK:
        raise SystemExit("unexpected committed lock seed")
    if git("rev-parse","HEAD:Cargo.toml").decode().strip() != MANIFEST:
        raise SystemExit("unexpected committed manifest")
    if parse(Path("Cargo.toml").read_bytes()) != parse(git("cat-file","blob",MANIFEST)):
        raise SystemExit("working manifest changed")
    seed = git("cat-file", "blob", LOCK)
    candidate = Path("Cargo.lock").read_bytes()
    old, new = parse(seed), parse(candidate)
    if sys.argv[1] == "pre" and old != new:
        raise SystemExit("initial working lock differs from reviewed blob")
    report = compare(old, new)
    report["seed_sha256"] = hashlib.sha256(seed).hexdigest()
    report["resolved_sha256"] = hashlib.sha256(candidate).hexdigest()
    evidence = Path("qa-evidence")
    evidence.mkdir(exist_ok=True)
    if sys.argv[1] == "post":
        (evidence/"lock-allowlist.json").write_text(json.dumps(report,indent=2),encoding="utf-8")
        (evidence/"resolved.lock").write_bytes(candidate)
    if report["added_or_changed"]:
        raise SystemExit("Unreviewed package identity; stop before any source downloads/build")
    print(f"ALLOWLIST_PASS mode={sys.argv[1]} seed={report['seed_count']} resolved={report['resolved_count']} removed={len(report['removed'])} added=0 edges_changed={len(report['dependency_edge_changes'])}")
    print("resolved_sha256="+report["resolved_sha256"])

if __name__ == "__main__":
    main()
