"""Motor para solos: una nota a la vez, siguiendo la altura continua.

Los modelos de "audio a MIDI" parten un bend en dos o tres notas. Aquí se sigue la curva de
altura y recién después se decide qué fue bend, ligado, slide o nota nueva."""
from __future__ import annotations
from dataclasses import dataclass
import numpy as np
from scipy.ndimage import median_filter
from scipy.signal import find_peaks

from . import notas_modelo as nm
from .audio import remuestrear
from .tipos import Nota

PASO = 128 / 16000          # 8 ms
GLISADO = 0.040             # una transición más corta que esto es un salto de traste, no un bend
MIN_NOTA = 0.045


@dataclass
class Curva:
    t: np.ndarray
    midi: np.ndarray        # altura continua, nan donde no hay
    conf: np.ndarray


def curva_f0(x: np.ndarray, sr: int, conf_min: float = 0.5, grave: float = 38, agudo: float = 91) -> Curva:
    from swift_f0 import SwiftF0
    x16 = remuestrear(x, sr, 16000)
    x16 = np.pad(x16, (0, 2048))
    det = SwiftF0()
    # dos pasadas corridas medio frame: resolución de 8 ms en vez de 16
    a, b = det.detect(x16, 16000), det.detect(x16[128:], 16000)
    t = np.concatenate([np.asarray(a.timestamps), np.asarray(b.timestamps) + PASO])
    hz = np.concatenate([np.asarray(a.pitch_hz), np.asarray(b.pitch_hz)])
    cf = np.concatenate([np.asarray(a.confidence), np.asarray(b.confidence)])
    db = np.concatenate([np.asarray(a.loudness_db), np.asarray(b.loudness_db)])
    o = np.argsort(t); t, hz, cf, db = t[o], hz[o], cf[o], db[o]
    m = 69 + 12 * np.log2(np.maximum(hz, 1) / 440)
    piso = np.percentile(db[np.isfinite(db)], 95) - 38
    ok = (cf >= conf_min) & (m > grave - 1) & (m < agudo + 1) & (db > piso)
    m = np.where(ok, m, np.nan)
    return Curva(t, m, cf)


def desvio_cents(c: Curva) -> tuple[float, float]:
    """Cuántos cents está corrida la grabación respecto de A=440, y qué tan consistente es (0..1)."""
    m = c.midi; quieto = np.abs(np.gradient(m)) < 0.04
    v = m[quieto & np.isfinite(m)]
    if len(v) < 20:
        return 0.0, 0.0
    z = np.exp(2j * np.pi * v).mean()
    return float(np.angle(z) / (2 * np.pi) * 100), float(abs(z))


def _flujo_grave(x22: np.ndarray) -> np.ndarray:
    """Cuánta energía nueva aparece bajo 2,5 kHz, relativa a lo normal del entorno. Un bend mueve la
    energía de lugar pero no la crea, así que separa una púa de una nota que solo está subiendo."""
    from scipy.ndimage import maximum_filter1d
    from scipy.signal import stft
    S = np.abs(stft(x22, nm.SR, nperseg=1024, noverlap=1024 - nm.HOP // 2, boundary="zeros")[2])[:117]
    L = np.log1p(200 * S / (np.percentile(S.max(0), 95) + 1e-9)); M = maximum_filter1d(L, 5, axis=0)
    f = np.pad(np.maximum(0, L[:, 4:] - M[:, :-4]).mean(0), (2, 2))
    return f / (median_filter(f, 121, mode="nearest") + 0.01)


def _flujo_total(x22: np.ndarray) -> np.ndarray:
    from scipy.ndimage import maximum_filter1d
    from scipy.signal import stft
    S = np.abs(stft(x22, nm.SR, nperseg=1024, noverlap=1024 - nm.HOP // 2, boundary="zeros")[2])
    L = np.log1p(200 * S / (np.percentile(S.max(0), 95) + 1e-9)); M = maximum_filter1d(L, 5, axis=0)
    return np.pad(np.maximum(0, L[:, 4:] - M[:, :-4]).mean(0), (2, 2))


def _marcar_ligados(notas: list[Nota], x22: np.ndarray, fraccion: float = 0.55) -> None:
    """Hammer-on y pull-off: cambia la nota sin silencio y casi sin golpe de púa."""
    f = _flujo_total(x22); k = [int(n.ini * nm.SR / (nm.HOP // 2)) for n in notas]
    g = np.array([f[max(0, q - 5):q + 9].max(initial=0) for q in k]); t = np.array([n.ini for n in notas])
    for i in range(1, len(notas)):
        a, b = notas[i - 1], notas[i]
        if b.slide or a.bend or not 1 <= abs(b.midi - a.midi) <= 5 or b.ini - a.fin > 0.03:
            if b.midi == a.midi or abs(b.midi - a.midi) > 5:
                b.ligada = False
            continue
        ref = np.percentile(g[np.abs(t - b.ini) < 4], 60)
        b.ligada = bool(g[i] < fraccion * ref)


def _ataques(A: nm.Activaciones, c: Curva, umbral: float, x22: np.ndarray) -> tuple[np.ndarray, np.ndarray]:
    """Púas: picos de la activación de ataque leída a lo largo de la altura que suena."""
    T = len(A.ataque); tf = np.arange(T) / nm.FPS
    idx = np.clip(np.round(tf / PASO).astype(int), 0, len(c.t) - 1); v = np.zeros(T)
    for q in range(T):
        # la altura válida es la que viene justo después del ataque
        for d in (2, 4, 6):
            j = min(idx[q] + d, len(c.t) - 1); m = c.midi[j]
            if np.isfinite(m):
                k = int(round(m)) - nm.MIDI0
                if 1 <= k < 87:
                    v[q] = max(v[q], A.ataque[q, k - 1:k + 2].max())
    k, pr = find_peaks(v, height=0.25, distance=4, prominence=0.12)
    f = _flujo_grave(x22); extra = np.array([f[max(0, 2 * q - 5):2 * q + 8].max(initial=0.1) for q in k])
    puntaje = pr["peak_heights"] + np.clip(0.12 * np.log2(np.maximum(extra, 0.1) / 4), -0.3, 0.3)
    # en medio de un bend el modelo cree oír la nota siguiente: ahí se exige más
    for i, q in enumerate(k):
        j = idx[q]; w = c.midi[max(0, j - 5):j + 9]
        if len(w) > 8 and np.isfinite(w).all():
            d = np.diff(median_filter(w, 3, mode="nearest"))
            if abs(d.sum()) > 0.35 and np.abs(d).max() < 0.42 and (np.sign(d[np.abs(d) > 0.02]) == np.sign(d.sum())).mean() > 0.85:
                puntaje[i] -= 0.22
    si = puntaje > umbral
    return tf[k][si] - 0.006, puntaje[si]


def transcribir(x: np.ndarray, sr: int, cents: float | None = None, umbral_pua: float = 0.80,
                conf_min: float = 0.5, A: nm.Activaciones | None = None,
                grave: float = 38) -> tuple[list[Nota], Curva, float]:
    c = curva_f0(x, sr, conf_min, grave)
    if cents is None:
        cents, _ = desvio_cents(c)
    m = c.midi - cents / 100
    x22 = remuestrear(x, sr, nm.SR)
    A = A or nm.activaciones(x22, cents)
    tp, _ = _ataques(A, c, umbral_pua, x22)

    # tramos con altura, cerrando hoyos cortos
    ok = np.isfinite(m); i = 0; tramos = []
    while i < len(m):
        if not ok[i]:
            i += 1; continue
        j = i
        while j + 1 < len(m) and (ok[j + 1] or ok[j + 1:j + 5].any()):
            j += 1
        while not ok[j]:
            j -= 1
        tramos.append((i, j + 1)); i = j + 1
    notas: list[Nota] = []
    for a, b in tramos:
        if (b - a) * PASO < MIN_NOTA:
            continue
        seg = m[a:b]; g = np.isfinite(seg)
        seg = np.interp(np.arange(b - a), np.flatnonzero(g), seg[g]); seg = median_filter(seg, 3, mode="nearest")
        t0 = c.t[a]; cortes = [0]
        for tt in tp:
            k = int(round((tt - t0) / PASO))
            if 4 < k < b - a - 3:
                cortes.append(k)
        cortes = sorted(set(cortes)) + [b - a]
        for n, (u, v) in enumerate(zip(cortes[:-1], cortes[1:])):
            pua = n > 0 or bool(np.any(np.abs(tp - (t0 + u * PASO)) < 0.05))
            notas += _notas_de_pulsada(seg[u:v], t0 + u * PASO, pua or not notas or notas[-1].fin < t0 - 0.06,
                                       notas[-1] if notas and n > 0 else None, seg, u)
    notas = _limpiar(notas, A, x22)
    _marcar_ligados(notas, x22)
    return notas, c, cents


def _movimientos(s: np.ndarray) -> list[tuple[int, int, float, float]]:
    """Tramos donde la altura se mueve en una dirección: (inicio, fin, semitonos, duración 15-85%)."""
    if len(s) < 6:
        return []
    z = np.convolve(np.pad(s, 1, "edge"), np.ones(3) / 3, "valid"); v = np.gradient(z) / PASO
    sg = np.where(v > 5, 1, np.where(v < -5, -1, 0)); mov = []; i = 0
    while i < len(sg):
        if sg[i] == 0:
            i += 1; continue
        j = i
        while j + 1 < len(sg) and (sg[j + 1] == sg[i] or (sg[i] in sg[j + 1:j + 5] and -sg[i] not in sg[j + 1:j + 5])):
            j += 1
        a, b = i, j
        while a > 0 and (z[a] - z[a - 1]) * sg[i] > 0.012:
            a -= 1
        while b + 1 < len(z) and (z[b + 1] - z[b]) * sg[i] > 0.012:
            b += 1
        mov.append((a, b, float(z[b] - z[a]))); i = j + 1
    # vibrato ancho: idas y vueltas parecidas, a 4-9 Hz
    fuera = set()
    for k in range(len(mov) - 2):
        t = mov[k:k + 3]
        if all(abs(q[2]) < 1.6 for q in t) and t[0][2] * t[1][2] < 0 and t[1][2] * t[2][2] < 0 \
                and (t[2][0] - t[0][0]) * PASO < 0.26 and abs(sum(q[2] for q in t[:2])) < 0.5:
            fuera |= {k, k + 1, k + 2}
    res = []
    for k, (a, b, d) in enumerate(mov):
        if k in fuera or abs(d) < 0.6:
            continue
        f = (z[a:b + 1] - z[a]) / d
        res.append((a, b, d, (int(np.argmax(f > 0.85)) - int(np.argmax(f > 0.15))) * PASO))
    return res


def _notas_de_pulsada(s, t0, pua, previa, seg, u) -> list[Nota]:
    if len(s) < 3:
        return []
    mov = _movimientos(s)
    # la altura de la nota siguiente se asoma unos frames antes de su ataque: no es parte de esta
    if mov and (len(s) - mov[-1][0]) * PASO < 0.055 and mov[-1][0] > 3:
        s = s[:mov[-1][0] + 1]; mov = mov[:-1]
    niveles = []; bordes = [0] + [x for a, b, *_ in mov for x in (a, b)] + [len(s)]
    for k in range(len(mov) + 1):
        a, b = bordes[2 * k], bordes[2 * k + 1]
        w = s[a:b + 1] if b - a >= 2 else s[max(0, min(a, b)):max(a, b) + 1]
        niveles.append(float(np.median(w)) if len(w) else float(s[min(a, len(s) - 1)]))
    ini = 0
    # arrastre: los primeros frames todavía leen la nota anterior
    if previa is not None and mov and mov[0][0] * PASO < 0.05 and mov[0][3] <= _tope(mov[0][2]):
        antes = seg[max(0, u - 4):u]
        if len(antes) and abs(np.median(antes) - niveles[0]) < 0.7:
            mov = mov[1:]; niveles = niveles[1:]
    base = int(round(niveles[0])); salida: list[Nota] = []; doblada = 0.0
    nota = Nota(t0, t0, base, ligada=not pua)
    for (a, b, d, T), nivel in zip(mov, niveles[1:]):
        lento = T > _tope(d); rel = nivel - base
        if lento and ((d > 0 and rel <= 4.3) or doblada > 0) and rel > 0.6:
            doblada = rel; nota.bend = max(nota.bend, rel); continue   # bend, o bend que baja a medias
        if doblada > 0 and lento and abs(rel) <= 0.6:
            doblada = 0.0; continue                              # suelta el bend
        nuevo = int(round(nivel))
        if nuevo == base and doblada == 0:
            continue
        c = (a + b) // 2
        _cerrar(nota, t0, c, s, salida, a)
        base = nuevo; doblada = 0.0; nota = Nota(t0 + c * PASO, t0, base)
        nota.slide = lento or abs(d) > 5.5; nota.ligada = not nota.slide
    _cerrar(nota, t0, len(s), s, salida)
    return salida


def _tope(d: float) -> float:
    """Duración máxima de un salto de traste visto por el detector (que suaviza unos 40 ms)."""
    return GLISADO


def _cerrar(n: Nota, t0: float, fin: int, s, salida, quieto: int | None = None):
    """Cierra la nota y le anota bend y vibrato. `quieto`: hasta dónde la altura es de esta nota."""
    n.fin = t0 + fin * PASO
    if n.dur < MIN_NOTA - PASO:
        return
    a = max(0, int(round((n.ini - t0) / PASO))); w = s[a:(quieto or fin) + 1] - n.midi
    if n.bend and len(w) > 5:
        suave = np.convolve(np.pad(w, 2, "edge"), np.ones(5) / 5, "valid")
        n.bend = round(n.bend * 2) / 2
        k = np.unique(np.linspace(0, len(w) - 1, min(len(w), 24)).astype(int))
        n.curva = [(round(float(i * PASO), 3), round(float(np.clip(suave[i], 0, n.bend + 0.5)), 2)) for i in k]
    if len(w) * PASO > 0.28:
        z = w[len(w) // 3:]; z = z - np.convolve(np.pad(z, 12, "edge"), np.ones(25) / 25, "valid")
        hz = np.count_nonzero(np.diff(np.signbit(z))) / 2 / (len(z) * PASO)
        n.vibrato = bool(3.5 < hz < 9 and 0.08 < z.std() < 0.7)
    salida.append(n)


def _limpiar(notas: list[Nota], A, x22) -> list[Nota]:
    notas.sort(key=lambda n: n.ini)
    for n in notas:
        a, b = int(n.ini * nm.FPS), max(int(n.ini * nm.FPS) + 2, int(n.fin * nm.FPS)); k = n.midi - nm.MIDI0
        w = A.nota[a:b, max(0, k - 1):k + 2 + int(np.ceil(n.bend))]
        n.fuerza = float(w.max(1).mean()) if w.size else 0.0
    for a, b in zip(notas, notas[1:]):
        a.fin = min(a.fin, b.ini)
    # ecos del delay y restos de otros instrumentos: mucho más bajos que lo que suena alrededor
    vol = []
    for n in notas:
        w = x22[int(n.ini * nm.SR):int(min(n.fin, n.ini + 0.12) * nm.SR)]
        vol.append(20 * np.log10(np.sqrt(np.mean(w ** 2)) + 1e-9) if len(w) else -99)
    t = np.array([n.ini for n in notas]); vol = np.array(vol); quedan = []
    for n, v in zip(notas, vol):
        cerca = np.abs(t - n.ini) < 2.0
        if v < np.percentile(vol[cerca], 85) - 10 or n.fuerza < 0.35 or (n.dur < 0.06 and n.fuerza < 0.5) or n.dur < MIN_NOTA - PASO:
            continue
        # un ligado a la misma nota no existe: es la nota anterior que sigue sonando
        if quedan and n.midi == quedan[-1].midi and (n.ligada or n.slide) and not n.bend and n.ini - quedan[-1].fin < 0.05:
            quedan[-1].fin = n.fin; continue
        quedan.append(n)
    if quedan:
        quedan[0].ligada = quedan[0].slide = False
    for a, b in zip(quedan, quedan[1:]):
        if b.ini - a.fin > 0.06:                      # después de un silencio siempre hay púa
            b.ligada = b.slide = False
    return quedan
