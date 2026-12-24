"""Basic Pitch (Spotify, Apache 2.0) corrido directo con onnxruntime.

Se usa el modelo pero no el paquete: así no hay que instalar TensorFlow ni CoreML, y las
ventanas se cortan en múltiplos exactos del hop, con lo que el tiempo no se va corriendo."""
from __future__ import annotations
from dataclasses import dataclass
from functools import lru_cache
from pathlib import Path
import numpy as np

SR, HOP, VENTANA, FRAMES, BORDE = 22050, 256, 43844, 172, 15
FPS = SR / HOP
MIDI0 = 21


@dataclass
class Activaciones:
    nota: np.ndarray       # (T, 88)
    ataque: np.ndarray     # (T, 88)
    contorno: np.ndarray   # (T, 264), 3 por semitono


@lru_cache(maxsize=1)
def _sesion():
    import onnxruntime as ort
    o = ort.SessionOptions(); o.log_severity_level = 3
    return ort.InferenceSession(str(Path(__file__).parent / "modelos" / "basic_pitch.onnx"), o,
                                providers=["CPUExecutionProvider"])


def activaciones(x: np.ndarray, cents: float = 0.0) -> Activaciones:
    """x: mono a 22050 Hz. `cents`: desvío de la grabación. El modelo está hecho para A=440 y se pone
    sordo si la guitarra está 30 o 40 cents corrida, así que se le corrige la velocidad antes."""
    if abs(cents) > 6:
        from fractions import Fraction
        from scipy.signal import resample_poly
        vel = 2 ** (-cents / 1200); f = Fraction(1 / vel).limit_denominator(300)
        A = activaciones(resample_poly(x, f.numerator, f.denominator).astype(np.float32))
        q = np.arange(int(np.ceil(len(x) / HOP))) * f.numerator / f.denominator
        q = np.clip(np.round(q).astype(int), 0, len(A.nota) - 1)
        return Activaciones(A.nota[q], A.ataque[q], A.contorno[q])
    s = _sesion(); util = FRAMES - 2 * BORDE; T = int(np.ceil(len(x) / HOP)) or 1
    p = np.concatenate([np.zeros(BORDE * HOP, np.float32), x.astype(np.float32), np.zeros(VENTANA + util * HOP, np.float32)])
    nv = int(np.ceil(T / util)); salida = [[], [], []]
    for a in range(0, nv, 16):
        lote = np.stack([p[i * util * HOP: i * util * HOP + VENTANA] for i in range(a, min(a + 16, nv))])[..., None]
        r = s.run(["StatefulPartitionedCall:1", "StatefulPartitionedCall:2", "StatefulPartitionedCall:0"],
                  {s.get_inputs()[0].name: lote})
        for l, y in zip(salida, r):
            l.append(y[:, BORDE:BORDE + util].reshape(-1, y.shape[-1]))
    n, o, c = (np.concatenate(l)[:T] for l in salida)
    return Activaciones(n, o, c)
