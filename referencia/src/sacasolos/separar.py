"""Separación de pistas y elección del canal donde está la guitarra que interesa."""
from __future__ import annotations
import hashlib, logging, os, shutil, tempfile
from pathlib import Path
import numpy as np

from .audio import escribir_wav, leer

MODELOS = {"mejor": "BS-Roformer-SW.ckpt", "rapido": "htdemucs_6s.yaml"}
CACHE = Path(os.environ.get("SACASOLOS_CACHE", Path.home() / ".cache" / "sacasolos"))
PISTAS = ("guitar", "bass", "drums", "vocals", "piano", "other")


def _huella(ruta: Path) -> str:
    h = hashlib.sha1()
    with open(ruta, "rb") as f:
        while b := f.read(1 << 20):
            h.update(b)
    return h.hexdigest()[:16]


def separar(ruta: Path, calidad: str, ini: float = 0, fin: float | None = None, avisar=print) -> dict[str, Path]:
    """Devuelve la ruta de cada pista. Queda guardado: la segunda vez con la misma canción es inmediato."""
    modelo = MODELOS[calidad]; tramo = "" if fin is None and not ini else f"_{ini:g}-{fin or 0:g}"
    d = CACHE / "pistas" / f"{_huella(ruta)}_{Path(modelo).stem}{tramo}"
    listas = {p: d / f"{p}.flac" for p in PISTAS}
    if all(r.exists() for r in listas.values()):
        avisar("  ya estaba separada, uso lo guardado"); return listas
    try:
        from audio_separator.separator import Separator
    except ImportError:
        raise SystemExit("Falta el separador de pistas. Instala con:  uv tool install '.[separar]'\n"
                         "o pasa la guitarra ya aislada con --ya-separada")
    d.mkdir(parents=True, exist_ok=True); (CACHE / "modelos").mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as tmp:
        wav = escribir_wav(Path(tmp) / "cancion.wav", leer(ruta, 44100, ini, fin, mono=False), 44100)
        s = Separator(log_level=logging.ERROR, model_file_dir=str(CACHE / "modelos"), output_dir=tmp, output_format="FLAC")
        s.load_model(model_filename=modelo)
        for f in s.separate(str(wav)):
            f = Path(tmp) / Path(f).name; low = f.name.lower()
            for p in PISTAS:
                if f"({p})" in low:
                    shutil.move(str(f), listas[p])
    if not listas["guitar"].exists():
        raise SystemExit("El separador no entregó una pista de guitarra")
    n = len(leer(listas["guitar"], 44100, mono=False))
    for r in listas.values():
        if not r.exists():
            escribir_wav(r, np.zeros((n, 2), np.float32), 44100)
    return listas


def canales(x: np.ndarray) -> dict[str, np.ndarray]:
    """Versiones mono de una pista estéreo. En muchas mezclas el solo va al centro y las guitarras
    rítmicas abiertas a los lados: quedarse con lo que suena igual en ambos canales limpia bastante."""
    if x.ndim == 1:
        return {"todo": x}
    L, R = x[:, 0], x[:, 1]; todo = (L + R) / 2; rms = np.sqrt(np.mean(todo ** 2)) + 1e-9
    if np.sqrt(np.mean((L - R) ** 2)) < 0.03 * rms:
        return {"todo": todo}
    from scipy.signal import istft, stft
    kw = dict(fs=44100, nperseg=4096, noverlap=3072)
    A, B = stft(L, **kw)[2], stft(R, **kw)[2]
    pa, pb = np.abs(A) ** 2, np.abs(B) ** 2; igual = 2 * np.real(A * np.conj(B)) / (pa + pb + 1e-12)
    m = np.clip((igual - 0.6) / 0.3, 0, 1)
    centro = istft((A + B) / 2 * m, **kw)[1][:len(L)]
    lado = lambda P, X, Y: istft(P * np.clip((X / (X + Y + 1e-12) - 0.62) / 0.2, 0, 1), **kw)[1][:len(L)]
    return {"todo": todo, "centro": centro.astype(np.float32), "izq": lado(A, pa, pb).astype(np.float32),
            "der": lado(B, pb, pa).astype(np.float32)}


def elegir_canal(x: np.ndarray, sr: int, pedido: str = "auto") -> tuple[str, np.ndarray]:
    c = canales(x)
    if pedido != "auto":
        return (pedido, c[pedido]) if pedido in c else ("todo", c["todo"])
    if len(c) == 1:
        return "todo", c["todo"]
    from swift_f0 import SwiftF0
    from .audio import remuestrear
    det = SwiftF0(); ref = np.sqrt(np.mean(c["todo"] ** 2)); nota = {}
    for k, v in c.items():
        nivel = np.sqrt(np.mean(v ** 2)) / (ref + 1e-9)
        if nivel < 0.25:
            continue
        r = det.detect(remuestrear(v, sr, 16000), 16000); hz, cf = np.asarray(r.pitch_hz), np.asarray(r.confidence)
        # un solo limpio se lee como una altura segura y aguda; dos guitarras juntas confunden al detector
        nota[k] = float(np.mean(cf * (hz > 180))) + (0.04 if k == "todo" else 0)
    k = max(nota, key=nota.get) if nota else "todo"
    return k, c[k]
