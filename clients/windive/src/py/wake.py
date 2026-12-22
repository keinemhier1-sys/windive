"""Windive's wake word listener: "Hey Jarvis" or the user's own code word,
entirely on this PC.

Windive pipes the microphone in (PCM16, 24 kHz mono, stdin) and reads one
line per event from stdout: "ready", "wake <score>", "error <text>".
Nothing leaves the computer here; only what is said AFTER the wake word is
transcribed, by Windive, as with push to talk.

    python wake.py <dir> setup            install numpy + onnxruntime and the models
    python wake.py <dir> listen [nojarvis] run (nojarvis: only the own code word)
    python wake.py <dir> enroll [word]    learn the code word from <dir>/keyword/*.pcm

The own code word (17.12.2026): the user says it five times and one ordinary
sentence. Each take becomes a template: the sequence of openWakeWord speech
embeddings over the word. Live, the newest embeddings are compared with
every template by subsequence DTW (cosine distance); close enough wakes.
Templates of the user's own voice: it answers the user, and "Hey Jarvis"
stays for everyone. A trained head was tried first and woke on half of all
ordinary sentences: five takes are too few to train on, enough to compare.
"""

import hashlib
import os
import sys
import time
import urllib.request

DIR = sys.argv[1]
# Windive passes the folder for its Python's version (libs-cp313): numpy
# built for 3.12 does not load in 3.13, and the wake word went silent when
# a Windive update brought a newer Python (18.12.2026).
LIBS = os.environ.get("WINDIVE_WAKE_LIBS") or os.path.join(DIR, "libs")
MODELS = os.path.join(DIR, "models")
RELEASE = "https://github.com/dscripka/openWakeWord/releases/download/v0.5.1/"
FILES = {
    "melspectrogram.onnx": "ba2b0e0f8b7b875369a2c89cb13360ff53bac436f2895cced9f479fa65eb176f",
    "embedding_model.onnx": "70d164290c1d095d1d4ee149bc5e00543250a7316b59f31d056cff7bd3075c1f",
    "hey_jarvis_v0.1.onnx": "94a13cfe60075b132f6a472e7e462e8123ee70861bc3fb58434a73712ee0d2cb",
}
# 0.5 is openWakeWord's default; with a Bluetooth headset's narrow-band
# microphone "Hey Jarvis" often peaked just under it (17.12.2026: several
# tries before it answered). Near misses go to near.log to tune this.
THRESHOLD = 0.4
NEAR = 0.15
COOLDOWN = 2.0
KEYWORD = os.path.join(DIR, "keyword")
HEAD = os.path.join(KEYWORD, "head.npz")
SR = 16000
CHUNK = 1280  # 80 ms, one embedding step


def say(line):
    sys.stdout.write(line + "\n")
    sys.stdout.flush()


def setup():
    import subprocess

    os.makedirs(MODELS, exist_ok=True)
    for name, digest in FILES.items():
        path = os.path.join(MODELS, name)
        if os.path.isfile(path) and hashlib.sha256(open(path, "rb").read()).hexdigest() == digest:
            continue
        data = urllib.request.urlopen(RELEASE + name, timeout=60).read()
        if hashlib.sha256(data).hexdigest() != digest:
            raise SystemExit(f"{name}: Prüfsumme stimmt nicht, nichts gespeichert")
        with open(path + ".part", "wb") as f:
            f.write(data)
        os.replace(path + ".part", path)
    subprocess.run(
        [sys.executable, "-m", "pip", "install", "--quiet", "--disable-pip-version-check",
         # A folder with packages for another Python is replaced, not kept.
         "--upgrade", "--target", LIBS, "numpy", "onnxruntime"],
        check=True,
    )
    say("ok")


class Detector:
    """openWakeWord's streaming features: 80 ms in, one score out."""

    def __init__(self):
        import numpy as np
        import onnxruntime as ort

        self.np = np
        o = ort.SessionOptions()
        o.inter_op_num_threads = o.intra_op_num_threads = 1

        def load(name):
            s = ort.InferenceSession(os.path.join(MODELS, name), o, providers=["CPUExecutionProvider"])
            return s, s.get_inputs()[0].name

        self.mel, self.mel_in = load("melspectrogram.onnx")
        self.emb, self.emb_in = load("embedding_model.onnx")
        self.ww, self.ww_in = load("hey_jarvis_v0.1.onnx")
        self.head = Templates.load()
        self.rows = []  # newest embeddings, unit length, for the templates
        self.raw = np.zeros(0, np.float32)
        self.melbuf = np.ones((76, 32), np.float32)
        self.feat = np.zeros((16, 96), np.float32)
        self.n = 0
        # Warm up on noise, as openWakeWord does, so the first second of
        # real audio is not judged against an empty history.
        noise = np.random.default_rng(0).integers(-1000, 1000, 16000 * 2).astype(np.float32)
        for i in range(0, len(noise), 1280):
            self.step(noise[i:i + 1280])
        self.n = 0
        self.warm = (self.raw.copy(), self.melbuf.copy(), self.feat.copy())

    def reset(self):
        """Back to the warmed-up state, for the next clip."""
        raw, melbuf, feat = self.warm
        self.raw, self.melbuf, self.feat = raw.copy(), melbuf.copy(), feat.copy()
        self.n = 0
        self.rows = []

    def step(self, x):
        """80 ms of 16 kHz audio in; the newest 16 x 96 feature window."""
        np = self.np
        # 1280 new samples plus 480 before them: the mel frames of exactly
        # this chunk (openWakeWord's n_samples + 160*3).
        self.raw = np.concatenate([self.raw, x])[-1760:]
        spec = self.mel.run(None, {self.mel_in: self.raw[None, :]})[0].squeeze() / 10 + 2
        self.melbuf = np.vstack([self.melbuf, spec])[-120:]
        e = self.emb.run(None, {self.emb_in: self.melbuf[-76:][None, :, :, None]})[0].reshape(1, -1)
        self.feat = np.vstack([self.feat, e])[-16:]
        self.n += 1
        self.rows = (self.rows + [unit(e[0])])[-40:]
        return self.feat

    def chunk(self, x, loud=True):
        """(Hey Jarvis score, own code word distance or None) for 80 ms of
        audio. `loud`: there was sound lately (the DTW is skipped in quiet)."""
        self.step(x)
        if self.n <= 5:  # openWakeWord ignores its first five predictions too
            return 0.0, None
        jarvis = float(self.ww.run(None, {self.ww_in: self.feat[None, :, :]})[0].reshape(-1)[0])
        own = None
        if self.head is not None and loud and len(self.rows) >= self.head.span // 2:
            own = self.head.distance(self.np.stack(self.rows))
        return jarvis, own

    def sequence(self, clip):
        """The embedding rows of a 16 kHz clip, unit length (all of them:
        `rows` keeps only the newest for listening)."""
        self.reset()
        out = []
        for i in range(0, len(clip) - CHUNK + 1, CHUNK):
            self.step(clip[i:i + CHUNK].astype(self.np.float32))
            out.append(self.rows[-1])
        return self.np.stack(out)


class Templates:
    """The own code word: its takes as embedding sequences (unit rows)."""

    def __init__(self, seqs, thr):
        self.seqs, self.thr = seqs, float(thr)
        self.span = int(max(len(t) for t in seqs) * 1.4) + 1

    @staticmethod
    def load():
        if not os.path.isfile(HEAD):
            return None
        import numpy as np

        try:
            z = np.load(HEAD)
            cuts = np.cumsum(z["lens"])[:-1]
            return Templates(np.split(z["rows"], cuts), float(z["thr"]))
        except (OSError, KeyError, ValueError):
            return None  # an unreadable file: Hey Jarvis still works

    def save(self):
        import numpy as np

        np.savez(HEAD, rows=np.concatenate(self.seqs), lens=np.array([len(t) for t in self.seqs]), thr=self.thr)

    def distance(self, live):
        """Smallest DTW distance of any template ending at the newest row."""
        return min(sdtw(t, live[-int(len(t) * 1.4) - 1:]) for t in self.seqs)


def unit(a):
    import numpy as np

    return a / (np.linalg.norm(a, axis=-1, keepdims=True) + 1e-9)


def sdtw(t, live):
    """Subsequence DTW: template t may start anywhere in `live` but ends at
    its last row. Cosine distance per step, divided by the template length."""
    import numpy as np

    c = 1 - t @ live.T
    prev = c[0].copy()
    for i in range(1, len(t)):
        cur = np.empty_like(prev)
        cur[0] = prev[0] + c[i, 0]
        diag = np.minimum(prev[1:], prev[:-1])
        for k in range(1, len(prev)):
            cur[k] = c[i, k] + min(diag[k - 1], cur[k - 1])
        prev = cur
    return float(prev[-1]) / len(t)


def to16k(x):
    """24 kHz -> 16 kHz: every 1.5th sample, linearly interpolated."""
    import numpy as np

    n = len(x) * 2 // 3
    return np.interp(np.arange(n) * 1.5, np.arange(len(x)), x)


def listen(jarvis=True):
    sys.path.insert(0, LIBS)
    import numpy as np

    d = Detector()
    if not jarvis and d.head is None:
        raise SystemExit("kein eigenes Codewort eingelernt")
    say("ready")
    pending = np.zeros(0, np.float32)
    last = 0.0
    peak = 0.0
    loud_until = 0.0
    src = sys.stdin.buffer
    while True:
        data = src.read(4800)  # 100 ms at 24 kHz
        if not data:
            return
        x = np.frombuffer(data[: len(data) // 2 * 2], np.int16).astype(np.float32)
        if len(x) and np.abs(x).max() > 1000:  # about 3 % of full scale
            loud_until = time.monotonic() + 1.5
        pending = np.concatenate([pending, to16k(x)])
        while len(pending) >= CHUNK:
            j, dist = d.chunk(pending[:CHUNK].astype(np.float32), time.monotonic() < loud_until)
            pending = pending[CHUNK:]
            j = j if jarvis else 0.0
            # The own word on the same 0..1 scale as Jarvis: its distance
            # threshold maps to THRESHOLD, closer is higher.
            own = min(1.0, THRESHOLD * d.head.thr / max(dist, 1e-6)) if dist is not None else 0.0
            score = max(j, own)
            now = time.monotonic()
            if score >= THRESHOLD and now - last > COOLDOWN:
                last = now
                peak = 0.0
                say(f"wake {score:.2f}")
            elif score >= NEAR:
                peak = max(peak, score)
            elif peak and score < NEAR / 3:
                near(peak)
                peak = 0.0


def near(score):
    """One line per near miss, the file kept small."""
    path = os.path.join(DIR, "near.log")
    try:
        if os.path.isfile(path) and os.path.getsize(path) > 20_000:
            os.replace(path, path + ".old")
        with open(path, "a", encoding="utf-8") as f:
            f.write(f"{time.strftime('%Y-%m-%d %H:%M:%S')} {score:.2f}\n")
    except OSError:
        pass


# ----------------------------------------------------------------- enrolling
def read_pcm24(path):
    import numpy as np

    data = open(path, "rb").read()
    return to16k(np.frombuffer(data[: len(data) // 2 * 2], np.int16).astype(np.float32))


def speech_span(x):
    """(start, end) sample of the speech in a clip: 10 ms frames above a
    tenth of the loudest frame's level."""
    import numpy as np

    f = 160
    n = len(x) // f
    if n == 0:
        return 0, len(x)
    rms = np.sqrt((x[: n * f].reshape(n, f) ** 2).mean(axis=1) + 1e-9)
    on = np.nonzero(rms > max(rms.max() * 0.1, 30))[0]
    if len(on) == 0:
        return 0, len(x)
    return int(on[0] * f), int((on[-1] + 1) * f)


# The embedding looks 775 ms back: the word's last sound is in the rows
# until about this many steps after it ends.
LAG_ROWS = 10
PAD = SR // 2


def padded(x, rng):
    import numpy as np

    return np.concatenate([rng.normal(0, 30, PAD), x, rng.normal(0, 30, PAD)])


def template(d, word, rng):
    rows = d.sequence(padded(word, rng))
    start = PAD // CHUNK
    end = start + -(-len(word) // CHUNK) + LAG_ROWS
    return rows[start:end]


def closest(d, templates, clip, rng):
    """The smallest distance of the templates anywhere in a clip."""
    rows = d.sequence(padded(clip, rng))
    span = templates.span
    # A clip shorter than half the longest template (a short take beside a
    # long one) left no window at all: "min() iterable argument is empty"
    # (17.12.2026). Then from its first row.
    first = min(span // 2, len(rows) - 1)
    return min(templates.distance(rows[max(0, k - span): k + 1]) for k in range(max(first, 0), len(rows)))


def enroll():
    """Learn the own code word from keyword/word*.pcm (and keyword/other*.pcm,
    ordinary speech of the user). Prints "ok <threshold> <takes> <other>"."""
    sys.path.insert(0, LIBS)
    import glob

    import numpy as np

    rng = np.random.default_rng(7)
    d = Detector()
    d.head = None
    words = []
    for p in sorted(glob.glob(os.path.join(KEYWORD, "word*.pcm"))):
        x = read_pcm24(p)
        a, b = speech_span(x)
        if SR // 5 <= b - a <= SR * 2:
            words.append(x[max(0, a - SR // 20): b + SR // 20])
    if len(words) < 3:
        raise SystemExit("zu wenige brauchbare Aufnahmen (mindestens 3, je 0,2 bis 2 Sekunden)")
    seqs = [template(d, w, rng) for w in words]
    # Each take against the others: how far apart the user's own takes are.
    own = []
    for i, w in enumerate(words):
        rest = Templates([t for k, t in enumerate(seqs) if k != i], 1.0)
        own.append(closest(d, rest, w, rng))
    all_t = Templates(seqs, 1.0)
    other = [closest(d, all_t, read_pcm24(p), rng) for p in sorted(glob.glob(os.path.join(KEYWORD, "other*.pcm")))]
    # The worst take alone set the bar: one mumbled take of five pulled it
    # up to the ordinary sentence (first real run, Bluetooth headset,
    # 17.12.2026: own 0.050, sentence 0.052). The second worst, with five.
    own.sort()
    near_own = own[-2] if len(own) >= 4 else own[-1]
    # Tried with Windows voices (17.12.2026): own takes 0.03-0.07, ordinary
    # sentences 0.17-0.19, "Hey Wendy" for "Hey Windi" 0.075. A third of the
    # way from the own takes to the nearest other speech, and never closer
    # to that speech than 85 % of its distance.
    far = min(other) if other else near_own * 3
    thr = min(max(near_own + (far - near_own) / 3, 0.035), 0.12, far * 0.85)
    Templates(seqs, thr).save()
    # "weak" when the word barely differs from ordinary speech on this mic.
    weak = " weak" if far < near_own * 1.5 else ""
    say(f"ok {thr:.3f} {near_own:.3f} {min(other) if other else 0:.3f}{weak}")


if __name__ == "__main__":
    try:
        cmd = sys.argv[2]
        if cmd == "setup":
            setup()
        elif cmd == "enroll":
            enroll()
        else:
            listen(jarvis="nojarvis" not in sys.argv[3:])
    except SystemExit:
        raise
    except BaseException as e:  # noqa: BLE001 - one line for Windive
        say(f"error {type(e).__name__}: {e}")
        raise SystemExit(1)
