"""Build and stage the official adapter executables for one native target."""

import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
TARGETS = ("x86_64-unknown-linux-gnu", "x86_64-apple-darwin",
           "aarch64-apple-darwin", "x86_64-pc-windows-msvc")


def stage(target, output, source):
    source = source.resolve()
    suffix = ".exe" if target.endswith("-windows-msvc") else ""
    ids = [entry["id"] for entry in json.loads((source / "hub/catalog.json").read_text(encoding="utf-8"))]
    args = [arg for adapter in ids for arg in ("--bin", f"timneh-adapter-{adapter}")]
    with tempfile.TemporaryDirectory(prefix="timneh-assets-") as temporary:
        target_dir = Path(temporary).resolve()
        cargo_home = Path(os.environ.get("CARGO_HOME") or Path.home() / ".cargo").resolve()
        env = {**os.environ, "CARGO_ENCODED_RUSTFLAGS": "\x1f".join(
            f"--remap-path-prefix={path}=/timneh-build/{name}"
            for path, name in ((source, "source"), (cargo_home, "cargo"), (target_dir, "artifacts"))
        )}
        subprocess.run(["cargo", "build", "--locked", "--release", "--target", target,
                        "--target-dir", str(target_dir), *args], cwd=source, env=env, check=True)
        binaries = target_dir / target / "release"
        for adapter in ids:
            binary = binaries / f"timneh-adapter-{adapter}{suffix}"
            result = subprocess.run([binary, "describe"], check=True, capture_output=True, timeout=15)
            manifest = json.loads(result.stdout)
            if manifest.get("name") != adapter or manifest.get("protocol") != 1:
                raise ValueError(f"Unexpected manifest for {adapter}.")
        output.mkdir(parents=True)
        for adapter in ids:
            name = f"timneh-adapter-{adapter}"
            shutil.copy2(binaries / f"{name}{suffix}", output / f"{name}-{target}{suffix}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("target", choices=TARGETS)
    parser.add_argument("output", type=Path, help="A new directory for the verified executables")
    parser.add_argument("--source", type=Path, default=ROOT, help="Build a separate source checkout")
    args = parser.parse_args()
    stage(args.target, args.output, args.source)
