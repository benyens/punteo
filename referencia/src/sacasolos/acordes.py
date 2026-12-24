"""Motor polifónico: riffs, acordes y arpegios, con varias notas a la vez."""
from __future__ import annotations
import numpy as np
from scipy.signal import argrelmax

from . import notas_modelo as nm
from .tipos import Nota


def transcribir(A: nm.Activaciones, umbral_ataque: float = 0.5, umbral_nota: float = 0.3, grave: int = 33,
                agudo: int = 88, min_seg: float = 0.07) -> list[Nota]:
    """Decodifica las activaciones en notas (mismo criterio que el decodificador original de Basic Pitch)."""
    F, O = A.nota.copy(), A.ataque.copy(); T = len(F)
    if T < 4:
        return []
    for M in (F, O):
        M[:, :max(0, grave - nm.MIDI0)] = 0; M[:, agudo - nm.MIDI0 + 1:] = 0
    # ataques implícitos: saltos bruscos de la activación de nota
    dif = np.minimum(np.diff(F, axis=0, prepend=F[:1]), F - np.vstack([F[:2], F[:-2]])); dif = np.maximum(dif, 0)
    if dif.max() > 0:
        O = np.maximum(O, O.max() * dif / dif.max())
    pico = np.zeros_like(O); k = argrelmax(O, axis=0); pico[k] = O[k]
    ts, ps = np.where(pico >= umbral_ataque); resto = F.copy(); notas = []; tol = 11; corto = int(min_seg * nm.FPS)
    for t, p in sorted(zip(ts, ps), key=lambda q: -q[0]):
        if t >= T - 1:
            continue
        i, malos = t + 1, 0
        while i < T - 1 and malos < tol:
            malos = malos + 1 if resto[i, p] < umbral_nota else 0
            i += 1
        i -= malos
        if i - t <= corto:
            continue
        fuerza = float(F[t:i, p].mean())
        resto[t:i, max(0, p - 1):p + 2] = 0
        notas.append(Nota(t / nm.FPS, i / nm.FPS, int(p) + nm.MIDI0, fuerza))
    notas.sort(key=lambda n: (n.ini, n.midi))
    return _sin_fantasmas(notas)


def _sin_fantasmas(notas: list[Nota]) -> list[Nota]:
    """La distorsión inventa armónicos: saca la octava o la quinta+octava débil que calza con otra más grave."""
    fuera = set()
    for i, a in enumerate(notas):
        for j in range(max(0, i - 8), min(len(notas), i + 9)):
            b = notas[j]
            if j != i and abs(a.ini - b.ini) < 0.05 and a.midi - b.midi in (12, 19, 24, 28, 31, 36) and a.fuerza < 0.72 * b.fuerza:
                fuera.add(i)
    return [n for i, n in enumerate(notas) if i not in fuera]
