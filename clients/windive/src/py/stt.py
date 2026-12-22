"""Speech recognition on this PC for Windive (Freefall's local_speech).

argv: <brain src> <libs dir> setup|serve [carrier.wav]

setup  installs onnx-asr (and numpy + onnxruntime when missing) into the libs
       folder and downloads the speech model, each file checked against the
       SHA-256 in Freefall's catalog. Prints "progress N" lines, then "ok".
serve  loads the model once and answers on stdin/stdout: a 4-byte
       little-endian length, then that many bytes of PCM16 24 kHz mono in;
       one line of text out. Prints "ready" once the model is loaded.
       The length's top bit marks an answer to a yes/no question: it is heard
       behind the carrier ("Die Antwort ist:"), so the model knows the
       language. A lone "Ja" came out as "Yeah" or in Cyrillic, and a thump
       as "Yeah" (19.12.2026); behind the carrier all came out right.
"""

import importlib.machinery
import os
import re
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
    # Built for another Python they are as good as missing.
    ext = importlib.machinery.EXTENSION_SUFFIXES[0]
    fit = os.path.isfile(os.path.join(libs, "numpy", "_core", "_multiarray_umath" + ext))
    for mod, pkg in (("numpy", "numpy"), ("onnxruntime", "onnxruntime")):
        if not fit or not os.path.isdir(os.path.join(libs, mod)):
            want.append(pkg)
    if not os.path.isdir(os.path.join(libs, "onnx_asr")) or len(want) > 1:
        # --no-deps: numpy and onnxruntime are the only ones it needs, and the
        # wake word already uses the versions in this folder.
        subprocess.run(
            [sys.executable, "-m", "pip", "install", "--quiet", "--disable-pip-version-check",
             "--no-deps", "--upgrade", "--target", libs, *want],
            check=True,
        )
    from freefall.audio import local_speech

    if not local_speech.installed(SPEC):
        local_speech.install(SPEC, lambda f: print(f"progress {int(f * 100)}", flush=True))
    print("ok", flush=True)


CARRIER = re.compile(r"^.*?\bantwort ist\b[\s.,:;\u2013-]*", re.IGNORECASE)


def load_carrier(model):
    """The spoken "Die Antwort ist:" as samples, or None when it is missing
    or not understood (a PC without a German voice)."""
    try:
        import numpy as np

        with open(sys.argv[4], "rb") as f:
            x = np.frombuffer(f.read()[44:], dtype="<i2")
        loud = np.flatnonzero(np.abs(x.astype(int)) > 400)
        x = x[loud[0] : loud[-1]].tobytes() + bytes(2 * 24000 * 3 // 20)
        return x if CARRIER.match(model.transcribe(x + bytes(24000), 24000)) else None
    except Exception:  # without it answers are heard like everything else
        return None


def answer(model, carrier, pcm):
    if carrier is not None:
        text = model.transcribe(carrier + pcm, 24000)
        if CARRIER.match(text):
            return CARRIER.sub("", text)
    return model.transcribe(pcm, 24000)


def serve():
    paths()
    from freefall.audio import local_speech

    model = local_speech.Model(SPEC)
    carrier = load_carrier(model)
    print("ready", flush=True)
    # Windows would write the console code page; Windive reads UTF-8.
    sys.stdout.reconfigure(encoding="utf-8", newline="\n")
    stdin, stdout = sys.stdin.buffer, sys.stdout
    while True:
        head = stdin.read(4)
        if len(head) < 4:
            return
        (n,) = struct.unpack("<I", head)
        pcm = stdin.read(n & 0x7FFFFFFF)
        try:
            text = answer(model, carrier, pcm) if n >> 31 else model.transcribe(pcm, 24000)
        except Exception as exc:  # one bad utterance must not end the service
            text = ""
            print(f"error {type(exc).__name__}: {exc}", file=sys.stderr, flush=True)
        stdout.write(" ".join(text.split()) + "\n")
        stdout.flush()


if __name__ == "__main__":
    {"setup": setup, "serve": serve}[sys.argv[3]]()
