"""Prepare an isolated, existing-tool-only PNG comparison; no installation."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess

root = Path(__file__).resolve().parents[2]
app = root / "web-app"
stage = app / ".cache/png-filter0-ctx_c0b7fc0922db"
stage.mkdir(parents=True, exist_ok=True)
donor = Path("/Users/jhpark/code/myService/Paint/myPaint/web-app/node_modules")
destination = app / "node_modules"
destination.mkdir(exist_ok=True)
queue = ["tsx", "typescript", "prettier", "fflate", "pako", "@types/node", "buffer", "jpeg-js", "vite"]
seen = set()
packages = []
copied_bytes = 0
while queue:
    name = queue.pop(0)
    if name in seen:
        continue
    seen.add(name)
    source = donor / name
    if not (source / "package.json").is_file():
        raise RuntimeError(f"Missing installed tool dependency: {name}")
    package = json.loads((source / "package.json").read_text())
    dependencies = package.get("dependencies", {})
    optional = package.get("optionalDependencies", {})
    queue.extend(dependencies)
    # Only installed optional inputs; no download or enumeration of donor root.
    queue.extend(n for n in optional if (donor / n / "package.json").is_file())
    target = destination / name
    if target.exists():
        raise RuntimeError(f"Refuse to overwrite existing dependency: {target}")
    target.parent.mkdir(parents=True, exist_ok=True)
    for path in source.rglob("*"):
        if path.is_symlink():
            raise RuntimeError(f"Refuse donor package symlink: {path}")
        if path.is_file():
            copied_bytes += path.stat().st_size
    if copied_bytes > 190 * 1024 * 1024 or shutil.disk_usage(root).free < 8 * 1024**3:
        raise RuntimeError("Scoped storage budget exceeded")
    subprocess.run(["cp", "-cR", str(source), str(target)], check=True)
    bins = package.get("bin", {})
    if isinstance(bins, str):
        bins = {name.split("/")[-1]: bins}
    for binary, relative in bins.items():
        link = destination / ".bin" / binary
        link.parent.mkdir(exist_ok=True)
        link.symlink_to(os.path.relpath(target / relative, link.parent))
        if not link.resolve().is_relative_to(destination.resolve()):
            raise RuntimeError(f"Nonlocal bin: {link}")
    packages.append({"name": name, "version": package["version"], "source": str(source),
                     "copy": str(target), "dependencies": dependencies})

parent = "a7a5efe8dd7db1eab3ee1468b15daf468eeb798e"
baseline = "d16bd1bee4414783cf6dba01ca6611825097c950"
sources = []
for name in ("document.ts", "format.ts"):
    path = f"web-app/src/engine/{name}"
    body = subprocess.check_output(["git", "show", f"{parent}:{path}"], cwd=root)
    old = subprocess.check_output(["git", "show", f"{baseline}:{path}"], cwd=root)
    if body != old or (name == "document.ts" and body != (root / path).read_bytes()):
        raise RuntimeError(f"Unexpected parent/baseline/source: {path}")
    target = stage / "parent" / name
    target.parent.mkdir(exist_ok=True)
    target.write_bytes(body)
    sources.append({"path": path, "bytes": len(body), "physicalLOC": len(body.splitlines()),
                    "sha256": hashlib.sha256(body).hexdigest(), "baselineEqual": True,
                    "gitBlob": subprocess.check_output(["git", "rev-parse", f"{parent}:{path}"], cwd=root, text=True).strip()})
(stage / "tmp").mkdir(exist_ok=True)
(stage / "tsconfig-benchmark.json").write_text(json.dumps({
    "extends": "../../tsconfig.json", "include": ["../../tools/png-filter0-compare.ts"]
}, indent=4) + "\n")
(stage / "preparation.json").write_text(json.dumps({"parent": parent, "baseline": baseline,
    "source": sources, "dependencies": packages, "copiedBytes": copied_bytes,
    "node": subprocess.check_output(["node", "--version"], text=True).strip(),
    "platform": os.uname().sysname, "arch": os.uname().machine,
    "freeBytes": shutil.disk_usage(root).free}, indent=2) + "\n")
print(json.dumps({"packages": len(packages), "copiedBytes": copied_bytes, "stage": str(stage), "source": sources}, indent=2))
