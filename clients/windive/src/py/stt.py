"""Speech recognition on this PC for Windive (Freefall's local_speech).

argv: <brain src> <libs dir> setup|serve

setup  installs onnx-asr (and numpy + onnxruntime when missing) into the libs
       folder and downloads the speech model, each file checked against the
       SHA-256 in Freefall's catalog. Prints "progress N" lines, then "ok".
serve  loads the model once and answers on stdin/stdout: a 4-byte
       little-endian length, then that many bytes of PCM16 24 kHz mono in;
       one line of text out. Prints "ready" once the model is loaded.
"""

import os
import struct
import subprocess
import sys

SPEC = "parakeet:v3"
ONNX_ASR = "onnx-asr==0.13.0"  # Freefall's pin (pyproject.toml, local-stt extra)


def paths():
    src, libs = sys.argv[1], sys.argv[2]
    sys.path.insert(0, libs)
    if src:
        sys.path.insert(0, src)
    return libs


def setup():
    libs = paths()
    os.makedirs(libs, exist_ok=True)
    want = [ONNX_ASR]
    for mod, pkg in (("numpy", "numpy"), ("onnxruntime", "onnxruntime")):
        if not os.path.isdir(os.path.join(libs, mod)):
            want.append(pkg)
    if not os.path.isdir(os.path.join(libs, "onnx_asr")) or len(want) > 1:
        # --no-deps: numpy and onnxruntime are the only ones it needs, and the
        # wake word already uses the versions in this folder.
        subprocess.run(
            [sys.executable, "-m", "pip", "install", "--quiet", "--disable-pip-version-check",
             "--no-deps", "--target", libs, *want],
            check=True,
        )
    from freefall.audio import local_speech

    if not local_speech.installed(SPEC):
        local_speech.install(SPEC, lambda f: print(f"progress {int(f * 100)}", flush=True))
    print("ok", flush=True)


def serve():
    paths()
    from freefall.audio import local_speech

    model = local_speech.Model(SPEC)
    print("ready", flush=True)
    # Windows would write the console code page; Windive reads UTF-8.
    sys.stdout.reconfigure(encoding="utf-8", newline="\n")
    stdin, stdout = sys.stdin.buffer, sys.stdout
    while True:
        head = stdin.read(4)
        if len(head) < 4:
            return
        (n,) = struct.unpack("<I", head)
        pcm = stdin.read(n)
        try:
            text = model.transcribe(pcm, 24000)
        except Exception as exc:  # one bad utterance must not end the service
            text = ""
            print(f"error {type(exc).__name__}: {exc}", file=sys.stderr, flush=True)
        stdout.write(" ".join(text.split()) + "\n")
        stdout.flush()


if __name__ == "__main__":
    {"setup": setup, "serve": serve}[sys.argv[3]]()
