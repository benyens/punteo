"""Pulso, compases y cuantización."""
from __future__ import annotations
from dataclasses import dataclass, field
import os
import numpy as np

from .tipos import Nota


@dataclass
class Pulso:
    beats: np.ndarray            # segundos
    uno: np.ndarray              # índices de `beats` donde parte un compás
    fuente: str
    bpm: float = 0.0


@dataclass
class Evento:
    """Algo que suena (o un silencio) dentro de un beat, ya cuantizado."""
    ini: int                     # ranura dentro del beat
    largo: int                   # en ranuras
    notas: list = field(default_factory=list)      # vacío = silencio
    sigue: bool = False          # ligadura de prolongación con lo anterior


@dataclass
class Beat:
    division: int                # ranuras: 1, 2, 3, 4, 6 u 8
    eventos: list


def detectar(x: np.ndarray, sr: int, compas: int | None = None, bpm: float | None = None,
             bateria: np.ndarray | None = None) -> Pulso:
    """`x`: la mezcla completa. `bateria`: su pista separada, si está; ayuda al método de respaldo."""
    dur = len(x) / sr; mono = x if x.ndim == 1 else x.mean(1); beats = unos = None; fuente = ""
    if bpm is None and not os.environ.get("SACASOLOS_SIN_BEAT_THIS"):
        try:
            beats, unos = _beat_this(mono, sr); fuente = "Beat This!"
        except Exception as e:
            beats = None
    if beats is None or len(beats) < 4:
        y = mono
        if bateria is not None and np.sqrt(np.mean(bateria ** 2)) > 0.05 * np.sqrt(np.mean(mono ** 2)):
            y = bateria
        beats = _respaldo(y, sr, bpm); unos = None; fuente = f"{bpm:g} bpm a mano" if bpm else "método de respaldo"
    beats = np.asarray(beats, float)
    if len(beats) < 4:
        p = 60 / (bpm or 120); beats = np.arange(0, dur + p, p); fuente = "sin pulso claro, 120 bpm fijo"
    beats = _alisar(_completar(beats, dur)); per = float(np.median(np.diff(beats)))
    if compas:
        fase = 0
        if unos is not None and len(unos):
            q = [int(np.abs(beats - u).argmin()) % compas for u in unos]; fase = int(np.bincount(q, minlength=compas).argmax())
        idx = np.arange(fase, len(beats), compas)
    elif unos is not None and len(unos) > 1:
        idx = _compases(beats, np.asarray(unos), per)
    else:
        idx = np.arange(_fase_de_uno(mono, sr, beats), len(beats), 4)
    if not len(idx) or idx[0] != 0:
        idx = np.concatenate([[0], idx])                                # anacrusa: compás incompleto al principio
    return Pulso(beats, idx.astype(int), fuente, 60 / per)


def _beat_this(x, sr):
    import logging, torch
    from beat_this.inference import Audio2Beats
    logging.getLogger("beat_this").setLevel(logging.ERROR)
    dev = "cuda" if torch.cuda.is_available() else "mps" if torch.backends.mps.is_available() else "cpu"
    try:
        return Audio2Beats(checkpoint_path="final0", device=dev, dbn=False)(x, sr)
    except (RuntimeError, NotImplementedError):
        if dev == "cpu":
            raise
        return Audio2Beats(checkpoint_path="final0", device="cpu", dbn=False)(x, sr)


def _respaldo(x, sr, bpm=None):
    """Sin red neuronal: tempo fino por autocorrelación y programación dinámica sobre los golpes."""
    import librosa
    sr2, hop = 22050, 128; fps = sr2 / hop; y = librosa.resample(x, orig_sr=sr, target_sr=sr2)
    e = librosa.onset.onset_strength(y=y, sr=sr2, hop_length=hop, n_fft=1024, lag=3, max_size=3, aggregate=np.mean)
    e = np.maximum(0, e - np.convolve(e, np.ones(87) / 87, "same")); e = np.convolve(e, np.hanning(7) / 3, "same"); e /= e.std() + 1e-9
    n = np.arange(len(e))
    if bpm is None:
        f = np.fft.rfft(e, 2 * len(e)); ac = np.fft.irfft(np.abs(f) ** 2)[:len(e)]
        op = np.arange(55, 215, 0.25); lag = 60 * fps / op
        val = sum(np.interp(lag * k, n, ac) / k ** 0.5 for k in (1, 2, 4)) * np.exp(-0.5 * (np.log2(op / 118) / 0.7) ** 2)
        bpm = float(op[np.argmax(val)])
        fino = np.arange(bpm * 0.985, bpm * 1.015, 0.05)                    # muchos beats juntos dan el decimal
        bpm = float(fino[np.argmax([sum(np.interp(60 * fps / b * k, n, ac) for k in (4, 8, 12, 16) if 60 * fps / b * k < len(e)) for b in fino])])
    P = 60 * fps / bpm; J = e.copy(); atras = np.full(len(e), -1); d = np.arange(int(P * 0.6), int(P * 1.6)); c = 300 * np.log(d / P) ** 2
    for t in range(int(P * 1.6), len(e)):
        v = J[t - d] - c; k = int(v.argmax())
        if v[k] > 0:
            J[t] += v[k]; atras[t] = t - d[k]
    t = len(e) - int(P) + int(J[-int(P):].argmax()); r = []
    while t >= 0:
        r.append(t / fps); t = atras[t]
    return np.array(r[::-1]) - 0.020                                       # retraso propio de esta curva de golpes


def _alisar(b, w: int = 5):
    """Los detectores entregan beats con 10 o 20 ms de temblor; el pulso de verdad cambia suave."""
    r = b.copy(); i = np.arange(len(b))
    for k in range(len(b)):
        q = slice(max(0, k - w), k + w + 1); x = i[q] - k; v = b[q]
        p = np.polyfit(x, v, 1); malo = np.abs(v - np.polyval(p, x)) > 0.03
        if malo.any() and (~malo).sum() > 4:
            p = np.polyfit(x[~malo], v[~malo], 1)
        r[k] = p[1] if abs(p[1] - b[k]) < 0.06 else b[k]
    return r


def _completar(b, dur):
    """Rellena beats perdidos y extiende el pulso a todo el fragmento."""
    per = float(np.median(np.diff(b))); r = [b[0]]
    for t in b[1:]:
        d = t - r[-1]
        if d < 0.5 * per:
            continue
        k = max(1, int(round(d / per))) if d < 8 * per else 1
        r += [r[-1] + d * i / k for i in range(1, k + 1)]
    ini = [];  t = r[0] - per
    while t > -0.5 * per:
        ini.append(t); t -= per
    r = ini[::-1] + r
    while r[-1] < dur + per:
        r.append(r[-1] + per)
    return np.array(r)


def _compases(beats, unos, per):
    idx = sorted({int(np.abs(beats - u).argmin()) for u in unos if np.abs(beats - u).min() < 0.4 * per})
    if len(idx) < 2:
        return np.array(idx)
    comun = int(np.bincount(np.diff(idx)).argmax())
    # largos raros aislados suelen ser un "uno" perdido, no un cambio de compás
    r = [idx[0]]
    for a, b in zip(idx, idx[1:]):
        d = b - a
        if d > comun and d % comun == 0:
            r += list(range(a + comun, b, comun))
        r.append(b)
    q = r[0] - comun
    while q >= 0:
        r.insert(0, q); q -= comun
    while r[-1] + comun < len(beats):
        r.append(r[-1] + comun)
    return np.array(r)


def _fase_de_uno(x, sr, beats):
    """Sin detector de compás: el uno suele llevar el golpe más grave."""
    from scipy.signal import butter, sosfilt
    y = sosfilt(butter(2, 120, "lp", fs=sr, output="sos"), x) ** 2
    e = np.array([y[max(0, int((b - .02) * sr)):int((b + .08) * sr) + 1].sum() if b < len(x) / sr else 0 for b in beats])
    return int(np.argmax([e[f::4].mean() for f in range(4)]))


COSTO = {1: 0.0, 2: 0.25, 4: 0.7, 3: 1.1, 6: 1.9, 8: 2.4}


def cuantizar(notas: list[Nota], p: Pulso) -> list[Beat]:
    """Lleva cada nota a la subdivisión más simple que la explique, beat por beat."""
    nb = len(p.beats) - 1; per = 60 / p.bpm; eje = np.arange(nb + 1)
    if not notas:
        beats = [Beat(1, []) for _ in range(nb)]; _llenar(beats, (0, 0), (nb, 0), []); return beats
    # acordes: lo que ataca junto va junto
    grupos: list[list[int]] = []
    for i in np.argsort([n.ini for n in notas], kind="stable"):
        if grupos and notas[i].ini - notas[grupos[-1][0]].ini < 0.03 and not notas[i].ligada:
            grupos[-1].append(i)
        else:
            grupos.append([i])
    # el guitarrista (o el detector de beats) puede ir unos ms corrido respecto del pulso, siempre igual
    mejor = min((_ajustar(notas, grupos, p.beats, d, per)[0] + abs(d) * 25, d) for d in np.arange(-0.045, 0.046, 0.005))
    corr = mejor[1]; _, div, inicios = _ajustar(notas, grupos, p.beats, corr, per)
    fin = np.interp([n.fin - corr for n in notas], p.beats, eje)
    # fin de cada nota: se estira hasta la siguiente salvo que haya un silencio de verdad
    beats = [Beat(d, []) for d in div]
    puntos = [(b, q) for b, q, _ in inicios] + [(nb, 0)]
    if puntos[0] != (0, 0):
        _llenar(beats, (0, 0), puntos[0], [])
    for (b, q, g), sig in zip(inicios, puntos[1:]):
        a = b + q / div[b]; z = sig[0] + (sig[1] / div[sig[0]] if sig[0] < nb else 0); f = max(fin[i] for i in g)
        corte = sig
        if z - f > max(0.3, 0.12 / per) and f > a:
            bf = min(int(f), nb - 1); d = div[bf]; qf = int(np.ceil((f - bf) * d - 0.25))
            c = (bf + 1, 0) if qf >= d else (bf, qf)
            if c <= (b, q):
                c = (b, q + 1) if q + 1 < div[b] else (b + 1, 0)
            corte = min(c, sig)
        _llenar(beats, (b, q), corte, [notas[i] for i in g])
        if corte < sig:
            _llenar(beats, corte, sig, [])
    return beats


def _ajustar(notas, grupos, beats_t, corr, per):
    nb = len(beats_t) - 1; en = [[] for _ in range(nb + 1)]; total = 0.0
    pos = np.interp([np.mean([notas[i].ini for i in g]) - corr for g in grupos], beats_t, np.arange(nb + 1))
    for f, g in zip(pos, grupos):
        b = int(f)
        if f - b > 0.92 and b + 1 < nb:                                 # apenas antes del beat siguiente: es de ese
            b += 1
        en[min(b, nb - 1)].append((max(0.0, f - b), g))
    div = []; inicios = []                                              # (beat, ranura, grupo)
    for b in range(nb):
        mejor = None
        for d, c in COSTO.items():
            r = [int(round(f * d)) for f, _ in en[b]]
            err = sum(((f - q / d) * per / 0.025) ** 2 / 2 for (f, _), q in zip(en[b], r))
            choque = sum(x == y for x, y in zip(r, r[1:])) + sum(q >= d for q in r) * 0.9
            t = err + c * (1 + 0.35 * len(r)) + 6 * choque
            if mejor is None or t < mejor[0]:
                mejor = (t, d, r)
        total += mejor[0]; div.append(mejor[1]); usadas = {}
        for (f, g), q in zip(en[b], mejor[2]):
            q = min(q, mejor[1] - 1)
            if q not in usadas or len(g) > len(usadas[q]):              # dos ataques en la misma ranura: queda uno
                usadas[q] = g
        inicios += [(b, q, g) for q, g in sorted(usadas.items())]
    return total, div, inicios


def _llenar(beats, a, z, notas):
    b, q = a; primero = True
    while (b, q) < z and b < len(beats):
        tope = z[1] if b == z[0] else beats[b].division
        if tope > q:
            beats[b].eventos.append(Evento(q, tope - q, notas, sigue=bool(notas) and not primero)); primero = False
        b, q = b + 1, 0
