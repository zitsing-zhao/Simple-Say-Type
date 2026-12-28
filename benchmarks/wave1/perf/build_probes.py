"""Rebuild both release probes from pinned Git blobs in a new scratch directory."""
from hashlib import sha256
from pathlib import Path
import shutil
import subprocess
import sys

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
RUNNER = "benchmarks/asr/sensevoice-runner"
FILES = ["benchmarks/asr/common/harness.rs",
         *(f"{RUNNER}/{p}" for p in ("Cargo.lock", "Cargo.toml", "build.rs", "src/main.rs")),
         *(f"client/src-tauri/{p}" for p in ("resources/test_zh.wav", "src/defaults.rs",
           "src/models/gguf_asr.rs", "src/models/local_stream.rs", "src/models/local_vad.rs",
           "src/providers/asr_deepseek.rs"))]


def build(work, rev, stock=False):
    tree = work / (rev + "-warm" if stock else rev)
    tree.mkdir()
    for path in FILES:
        dest = tree / path
        dest.parent.mkdir(parents=True, exist_ok=True)
        dest.write_bytes(subprocess.check_output(["git", "show", f"{rev}:{path}"], cwd=ROOT))
    if not stock:
        instrument(tree / RUNNER / "src/main.rs")
    compile_runner(work, tree)


def instrument(main):
    source = main.read_text("utf8")
    # Keep the live feed, timing, worker and decoder untouched. Only change the outer loop.
    for old, new in [
        ('"live" => {', '"reload" | "idle" => {'),
        ("let r = ls::live(&pcm);", "let (r, probe) = reload_probe(&a[1], &pcm); out.line(probe);"),
    ]:
        if source.count(old) != 1:
            raise RuntimeError("unexpected runner layout")
        source = source.replace(old, new)
    main.write_text(source + "\n" + (HERE / "reload.rs").read_text("utf8"), "utf8")


def compile_runner(work, tree):
    target = work / "target"
    subprocess.run(["cargo", "build", "--locked", "--offline", "--release", "-j", "8",
                    "--target-dir", target], cwd=tree / RUNNER, check=True)
    release = target / "release"
    binary = release / "sensevoice-runner.exe"
    # Check that Cargo rebuilt the runner for this source tree.
    if str(tree) not in (release / "sensevoice-runner.d").read_text("utf8").replace("/", "\\"):
        raise RuntimeError("wrong source tree")
    output = tree / "bin"
    output.mkdir()
    for file in [binary, *release.glob("*.dll")]:
        shutil.copy2(file, output)
    print(tree.name, sha256(binary.read_bytes()).hexdigest(), flush=True)


if __name__ == "__main__":
    work = Path(sys.argv[1]).resolve()
    work.mkdir()
    for commit in ("5bccac6", "ddb58f7"):
        build(work, commit)
    build(work, "bd232d5")
    for commit in ("5bccac6", "ddb58f7"):
        build(work, commit, stock=True)
