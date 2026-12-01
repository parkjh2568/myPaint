"""Run only local checks admitted by the PNG slice, preserving every exit/log."""
import json
import os
from pathlib import Path
import subprocess
import sys
import time

root = Path(__file__).resolve().parents[2]
app = root / "web-app"
stage = app / ".cache/png-filter0-ctx_c0b7fc0922db"
checks = stage / "checks"
if checks.exists():
    raise RuntimeError(f"Use a fresh check output directory: {checks}")
checks.mkdir()
environment = dict(os.environ)
environment.update(TSX_DISABLE_CACHE="1", TMPDIR=str(stage / "tmp"),
                   npm_config_cache=str(stage / "npm-cache"), PYTHONDONTWRITEBYTECODE="1")
node = ["node", "--import", "./node_modules/tsx/dist/loader.mjs", "--test"]
commands = [
    ("parent-properties", node + ["tests/png-filter0.test.ts"], app,
     {"PAINT_PNG_CODEC": str(stage / "parent/format.ts"), "PAINT_PNG_EVIDENCE": str(stage / "parent-properties")}),
    ("codec-history-metadata", node + ["tests/format-compat.test.ts", "tests/core.test.ts",
     "tests/history.test.ts", "tests/metadata.test.ts"], app, {}),
    ("candidate-properties", node + ["tests/png-filter0.test.ts"], app,
     {"PAINT_PNG_PARENT": str(stage / "parent/format.ts"), "PAINT_PNG_EVIDENCE": str(stage / "candidate-final-properties")}),
    ("changed-format", ["node", "node_modules/prettier/bin/prettier.cjs", "--check",
     "src/engine/format.ts", "tests/png-filter0-fixture.ts", "tests/png-filter0.test.ts",
     "tools/png-filter0-compare.ts"], app, {}),
    ("typescript-vite-build", ["npm", "run", "build"], app, {}),
    ("benchmark-typescript", ["node", "node_modules/typescript/bin/tsc", "-p",
     ".cache/png-filter0-ctx_c0b7fc0922db/tsconfig-benchmark.json"], app, {}),
    ("python-build-stage", [sys.executable, "-B", "-m", "unittest", "discover", "-s", "tests", "-p", "test_*studio.py"], root, {}),
    ("python-stage", [sys.executable, "-B", "-m", "unittest", "discover", "-s", "tests", "-p", "test_stage_web.py"], root, {}),
    ("diff-check", ["git", "diff", "--check"], root, {}),
]
results = []
for name, command, cwd, extra in commands:
    started = time.monotonic()
    with (checks / (name + ".log")).open("w") as log:
        result = subprocess.run(command, cwd=cwd, env=environment | extra, stdout=log, stderr=subprocess.STDOUT)
    row = {"name": name, "command": command, "cwd": str(cwd), "environment": extra,
           "exit": result.returncode, "seconds": time.monotonic() - started, "log": name + ".log"}
    results.append(row)
    (checks / "results.json").write_text(json.dumps(results, indent=2) + "\n")
    print(json.dumps(row), flush=True)
sys.exit(1 if any(row["exit"] for row in results) else 0)
