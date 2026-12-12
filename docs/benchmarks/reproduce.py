"""Run both native implementations against identical guest bytes in a temporary copy."""
from __future__ import annotations

import json
from pathlib import Path
import shutil
import subprocess
import sys
from tempfile import TemporaryDirectory


HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent


def benchmark(work: Path) -> dict:
    output = subprocess.check_output(
        ["cargo", "run", "--release", "--locked", "-p", "engine", "--example", "perf"],
        cwd=work,
    )
    return json.loads(output)


def run(out: Path) -> None:
    out.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory(prefix="afterimage-bench-") as folder:
        work = Path(folder)
        for filename in ("Cargo.lock", "Cargo.toml", "rust-toolchain.toml"):
            if (ROOT / filename).exists():
                shutil.copy2(ROOT / filename, work)
        for folder_name in ("crates", "guests"):
            shutil.copytree(ROOT / folder_name, work / folder_name)
        patch = HERE / "copy-tail.patch"
        subprocess.run(["git", "apply", str(patch)], cwd=work, check=True)
        before = benchmark(work)
        subprocess.run(["git", "apply", "--reverse", str(patch)], cwd=work, check=True)
        after = benchmark(work)

    for key in ("guest_hash", "instructions", "seed", "fork_targets", "compiler", "profile"):
        if before[key] != after[key]:
            raise RuntimeError(f"inconsistent comparison for {key}")
    for name, run_data in [("native-before", before), ("native", after)]:
        (out / f"{name}.json").write_text(json.dumps(run_data, separators=(",", ":")) + "\n")
        print(name, "fork p50", run_data["fork"]["p50_ns"], "ns")
    print("Machine hash", after["guest_hash"])


if __name__ == "__main__":
    run(Path(sys.argv[1]) if len(sys.argv) > 1 else HERE)
