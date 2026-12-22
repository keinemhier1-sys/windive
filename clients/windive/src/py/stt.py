"""Speech recognition on this PC for Windive (Freefall's local_speech).

argv: <brain src> <libs dir> setup|setup-exact|serve [carrier.wav] [exact]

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

"exact" (22.12.2026): Whisper large-v3-turbo with its encoder on the graphics
card (DirectML, any DirectX 12 card). Parakeet guesses at short German
utterances: "Na du?" became "Nadu." On a processor Whisper
takes four seconds a sentence, on an RTX 4060 half a second. When the card
does not play along, Parakeet answers as before.
"""

import hashlib
import importlib.machinery
import os
import re
import struct
import subprocess
import sys
import time
import urllib.request

SPEC = "parakeet:v3"

EXACT = "whisper-large-v3-turbo-windive"
EXACT_URL = "https://huggingface.co/onnx-community/whisper-large-v3-turbo/resolve/360ebcde2559d60bb474678be3c1de9ef347d01a/"
# The names onnx-asr looks for; the encoder is the one with 4-bit weights,
# which a graphics card computes fastest.
EXACT_FILES = {
    "config.json": ("config.json", 1332, "35cd83669f75bc2867f3b3a4461850392d5e308cd6ea951c3700539883c28df1"),
    "vocab.json": ("vocab.json", 1036558, "e2aa043ef015641d363d8288e7c241c85e36a5c761fb303598e0710233344387"),
    "added_tokens.json": (
        "added_tokens.json",
        34648,
        "3c51f66c4c21f9e126970078f11ae77a78c74aee8df606ee9daba86e467108e0",
    ),
    "encoder_model_quantized.onnx": (
        "onnx/encoder_model_q4f16.onnx",
        369974078,
        "aafd3383f1aa372db0825a885730ebbbae7e34871ec0460428663c69641a63d0",
    ),
    "decoder_model_merged_quantized.onnx": (
        "onnx/decoder_model_merged_quantized.onnx",
        439936716,
        "61481bd3be3a445d5a4b9070e8f8b2c6cc4fbbbbdc9f0e7ed048a132b8b84e0d",
    ),
}
DIRECTML = "onnxruntime-directml==1.24.4"
# What Whisper writes when it hears nothing: the ends of its training videos.
GHOSTS = re.compile(
    r"untertitel|amara\.org|copyright (wdr|zdf|ard|swr)|zuschauen|abonnier|bis zum nächsten mal|^\W*$",
    re.IGNORECASE,
)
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


def directml(libs):
    """The graphics card's runtime, beside the packages of this Python."""
    head, tail = os.path.split(libs.rstrip("\\/"))
    return os.path.join(head, "dml-" + tail.removeprefix("libs-"))


def exact_dir():
    from freefall.audio import local_speech

    return os.path.join(os.path.dirname(str(local_speech.model_dir(SPEC))), EXACT)


def good(path, size, digest):
    if not os.path.isfile(path) or os.path.getsize(path) != size:
        return False
    with open(path, "rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest() == digest


def setup_exact():
    libs = paths()
    dml = directml(libs)
    ext = importlib.machinery.EXTENSION_SUFFIXES[0]
    if not os.path.isfile(os.path.join(dml, "onnxruntime", "capi", "onnxruntime_pybind11_state" + ext)) and not (
        os.path.isfile(os.path.join(dml, "onnxruntime", "capi", "onnxruntime_pybind11_state.pyd"))
    ):
        subprocess.run(
            [sys.executable, "-m", "pip", "install", "--quiet", "--disable-pip-version-check",
             "--no-deps", "--upgrade", "--target", dml, DIRECTML],
            check=True,
        )
    folder = exact_dir()
    os.makedirs(folder, exist_ok=True)
    total = sum(size for _, size, _ in EXACT_FILES.values())
    done = 0
    for name, (remote, size, digest) in EXACT_FILES.items():
        path = os.path.join(folder, name)
        if not good(path, size, digest):
            part = path + ".part"
            with urllib.request.urlopen(EXACT_URL + remote, timeout=60) as r, open(part, "wb") as f:
                got = 0
                while block := r.read(1 << 20):
                    f.write(block)
                    got += len(block)
                    print(f"progress {(done + got) * 100 // total}", flush=True)
            if not good(part, size, digest):
                os.remove(part)
                raise SystemExit(f"{name}: Prüfsumme stimmt nicht, nichts gespeichert")
            os.replace(part, path)
        done += size
    load_exact()  # raises with the reason when this PC cannot
    print("ok", flush=True)


def load_exact():
    """Whisper with its encoder on the graphics card. Raises when there is no
    card or it is too slow to be worth it."""
    sys.path.insert(0, directml(sys.argv[2]))
    import numpy as np
    import onnxruntime as ort

    if "DmlExecutionProvider" not in ort.get_available_providers():
        raise SystemExit("keine passende Grafikkarte (DirectX 12)")
    import onnx_asr
    from onnx_asr.models import whisper

    plain = whisper.create_onnx_session

    def session(model, options, **kw):
        if "encoder" not in os.path.basename(str(model)):
            return plain(model, options, **kw)
        o = ort.SessionOptions()
        o.enable_mem_pattern = False  # DirectML asks for both
        o.execution_mode = ort.ExecutionMode.ORT_SEQUENTIAL
        o.log_severity_level = 3
        return ort.InferenceSession(str(model), o, providers=["DmlExecutionProvider", "CPUExecutionProvider"])

    def encode(self, waves, lens):
        features = whisper._Whisper._encode(self, waves, lens).numpy()
        out = self._encoder.run(None, {"input_features": features})[0]
        return ort.OrtValue.ortvalue_from_numpy(out.astype(np.float32))

    whisper.create_onnx_session = session
    whisper.WhisperHf._encode = encode
    opts = ort.SessionOptions()
    opts.intra_op_num_threads = max(2, min(8, (os.cpu_count() or 4) // 2))
    opts.log_severity_level = 3
    asr = onnx_asr.load_model(
        "whisper", exact_dir(), quantization="quantized", sess_options=opts, providers=["CPUExecutionProvider"]
    )
    # The decoder runs on the processor: its state stays there too.
    lang = "de"  # as with the cloud (ui.rs, TALK_LANGUAGE)

    class Exact:
        def transcribe(self, pcm, rate):
            wave = np.frombuffer(pcm[: len(pcm) // 2 * 2], np.int16).astype(np.float32) / 32768
            if len(wave) < rate // 10 or not len(wave) or np.abs(wave).max() < 0.01:
                return ""
            at = np.arange(int(len(wave) * 16000 / rate)) * rate / 16000
            wave = np.interp(at, np.arange(len(wave)), wave).astype(np.float32)
            # Whisper hears 30 seconds at a time; longer talk in pieces, cut
            # at the quietest spot.
            out = []
            while len(wave):
                cut = len(wave)
                if cut > 29 * 16000:
                    tail = np.abs(wave[22 * 16000 : 29 * 16000])
                    steps = tail[: len(tail) // 1600 * 1600].reshape(-1, 1600).max(axis=1)
                    cut = 22 * 16000 + int(steps.argmin()) * 1600 + 800
                text = str(asr.recognize(wave[:cut], sample_rate=16000, language=lang)).strip()
                if not GHOSTS.search(text):
                    out.append(text)
                wave = wave[cut:]
            return " ".join(out)

    model = Exact()
    noise = (np.random.default_rng(1).normal(0, 900, 24000)).astype("<i2").tobytes()
    model.transcribe(noise, 24000)  # the card compiles its programs
    t = time.perf_counter()
    model.transcribe(noise, 24000)
    if time.perf_counter() - t > 2.5:
        raise SystemExit("die Grafikkarte ist dafür zu langsam")
    return model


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

    exact = None
    if "exact" in sys.argv[5:]:
        try:
            exact = load_exact()
        except BaseException as exc:  # SystemExit too: Parakeet takes over
            print(f"error {type(exc).__name__}: {exc}", file=sys.stderr, flush=True)
    model = local_speech.Model(SPEC)
    carrier = load_carrier(model)

    def hear(pcm, asked):
        if exact is None:
            return answer(model, carrier, pcm) if asked else model.transcribe(pcm, 24000)
        text = exact.transcribe(pcm, 24000)
        # Out of noise Whisper makes "Amen." or "Vielen Dank."; Parakeet
        # hears nothing there. A knock must never answer a question.
        if text and (asked or len(text.split()) <= 4):
            check = answer(model, carrier, pcm) if asked else model.transcribe(pcm, 24000)
            if not re.search(r"\w", check):
                return ""
        return text

    print("ready exact" if exact else "ready", flush=True)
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
            text = hear(pcm, n >> 31)
        except Exception as exc:  # one bad utterance must not end the service
            text = ""
            print(f"error {type(exc).__name__}: {exc}", file=sys.stderr, flush=True)
        stdout.write(" ".join(text.split()) + "\n")
        stdout.flush()


if __name__ == "__main__":
    {"setup": setup, "setup-exact": setup_exact, "serve": serve}[sys.argv[3]]()
