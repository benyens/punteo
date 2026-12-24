from __future__ import annotations
import shutil, subprocess, tempfile
from pathlib import Path
import numpy as np


def _ffmpeg() -> str:
    f = shutil.which("ffmpeg")
    if not f:
        raise SystemExit("Falta ffmpeg. En Mac: brew install ffmpeg")
    return f


def leer(ruta, sr: int, ini: float = 0.0, fin: float | None = None, mono: bool = True) -> np.ndarray:
    """Decodifica cualquier formato a float32. Mono: (n,), estéreo: (n, 2)."""
    cmd = [_ffmpeg(), "-v", "error", "-ss", str(ini), "-i", str(ruta)]
    if fin is not None:
        cmd += ["-t", str(fin - ini)]
    cmd += ["-vn", "-ac", "1" if mono else "2", "-ar", str(sr), "-f", "f32le", "-"]
    p = subprocess.run(cmd, capture_output=True)
    if p.returncode:
        raise SystemExit(f"No pude leer {ruta}:\n{p.stderr.decode(errors='replace').strip()}")
    x = np.frombuffer(p.stdout, np.float32).copy()
    return x if mono else x.reshape(-1, 2)


def escribir_wav(ruta, x: np.ndarray, sr: int) -> Path:
    import soundfile as sf
    sf.write(str(ruta), x, sr, subtype="PCM_16")
    return Path(ruta)


def a_mp3(x: np.ndarray, sr: int, kbps: int = 160) -> bytes:
    canales = 1 if x.ndim == 1 else x.shape[1]
    # a un archivo y no a un pipe: ffmpeg tiene que volver atrás a anotar el relleno inicial del mp3,
    # o el navegador reproduce el audio unos 25 ms corrido respecto de la tab
    with tempfile.TemporaryDirectory() as d:
        f = Path(d) / "a.mp3"
        p = subprocess.run([_ffmpeg(), "-v", "error", "-f", "f32le", "-ar", str(sr), "-ac", str(canales), "-i", "-",
                            "-b:a", f"{kbps}k", str(f)], input=np.ascontiguousarray(x, np.float32).tobytes(), capture_output=True)
        if p.returncode:
            raise SystemExit(p.stderr.decode(errors="replace"))
        return f.read_bytes()


def remuestrear(x: np.ndarray, a: int, b: int) -> np.ndarray:
    if a == b:
        return x
    from math import gcd
    from scipy.signal import resample_poly
    g = gcd(a, b)
    return resample_poly(x, b // g, a // g, axis=0).astype(np.float32)
