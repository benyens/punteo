"""En qué cuerda y traste tocar cada nota.

El audio solo dice la altura; la misma nota sale en hasta cinco lugares del mástil. Se elige el camino
completo que menos hace trabajar la mano izquierda (Viterbi sobre cuerda, traste y posición de la mano)."""
from __future__ import annotations
from itertools import product
import numpy as np

from .tipos import Nota

TRASTES = 24


def _grupos(notas: list[Nota]) -> list[list[Nota]]:
    g: list[list[Nota]] = []
    for n in sorted(notas, key=lambda n: (n.ini, n.midi)):
        if g and n.ini - g[-1][0].ini < 0.03 and not n.ligada:
            g[-1].append(n)
        else:
            g.append([n])
    return g


def _lugares(n: Nota, c, solo: bool, cejilla: int) -> list[tuple[int, int, float]]:
    r = []
    for s, aire in enumerate(c):
        t = n.midi - aire - cejilla
        if not 0 <= t <= TRASTES - cejilla or t + np.ceil(n.bend) > TRASTES + 5:
            continue
        costo = 0.02 * abs(t - 8) + (0.25 * (t - 17) if t > 17 else 0)
        desde_aguda = len(c) - 1 - s
        if t == 0:
            costo += (0.9 if solo else -0.1) + (0.6 if n.vibrato else 0)
        if n.bend:
            if t == 0:
                continue
            costo += [0.1, 0.0, 0.0, 0.9, 2.0, 2.5, 3, 3][desde_aguda] + (0.35 * (5 - t) if t < 5 else 0)
        r.append((s, t, costo))
    return r


def _formas(g: list[Nota], c, solo, cejilla):
    """Cada forma: ([(cuerda, traste)...], posición de la mano, costo)."""
    ops = [_lugares(n, c, solo, cejilla) for n in g]; formas = []
    if any(not o for o in ops):
        return formas
    for combo in product(*ops):
        s = [x[0] for x in combo]
        if len(set(s)) < len(s):
            continue
        p = [x[1] for x in combo if x[1] > 0]; costo = sum(x[2] for x in combo) / len(combo)
        if len(combo) > 1:
            ancho = max(p) - min(p) if p else 0
            if ancho > 5:
                continue
            costo += 0.4 * ancho + 0.25 * (max(s) - min(s) + 1 - len(s)) + (0.5 if s != sorted(s) else 0)
        if not p:                                                      # al aire la mano sigue donde estaba
            formas += [([(x[0], x[1]) for x in combo], pos, costo + (0.05 * pos if solo else 0.02 * pos)) for pos in range(1, 20)]; continue
        for pos in range(max(1, max(p) - 4), min(p) + 1):              # dedo 1 en `pos`; meñique hasta +3, +4 estirando
            estirar = 0.45 if max(p) - pos == 4 else 0
            bend_mal = 0.5 if any(n.bend for n in g) and max(p) - pos == 0 else 0     # se dobla con el 3er dedo
            formas.append(([(x[0], x[1]) for x in combo], pos, costo + estirar + bend_mal))
    formas.sort(key=lambda f: f[2])
    return formas[:120]


def digitar(notas: list[Nota], cuerdas: tuple[int, ...], solo: bool = True, cejilla: int = 0) -> list[Nota]:
    """Asigna cuerda y traste a cada nota. Devuelve las que no caben en el mástil (y las quita de la lista)."""
    malas = [n for n in notas if not _lugares(n, cuerdas, solo, cejilla)]
    notas[:] = [n for n in notas if n not in malas]
    grupos = _grupos(notas); etapas = []
    for g in grupos:
        g = g[:len(cuerdas)]; f = _formas(g, cuerdas, solo, cejilla)
        while not f and len(g) > 1:                                    # acorde imposible: sobra la nota más débil
            debil = min(g, key=lambda n: n.fuerza); g = [n for n in g if n is not debil]
            malas.append(debil); f = _formas(g, cuerdas, solo, cejilla)
        if f:
            etapas.append((g, f))
    if not etapas:
        return malas
    J = np.array([f[2] for f in etapas[0][1]]); atras = []
    for (ga, fa), (gb, fb) in zip(etapas, etapas[1:]):
        dt = gb[0].ini - ga[0].ini; silencio = gb[0].ini - max(n.fin for n in ga)
        apuro = 1 / (0.35 + min(dt, 1.5)) if silencio < 0.4 else 0.35   # con tiempo de sobra moverse sale barato
        pegada = len(gb) == 1 and len(ga) == 1 and (gb[0].ligada or gb[0].slide)
        T = np.empty((len(fa), len(fb)))
        for i, (la, pa, _) in enumerate(fa):
            for j, (lb, pb, _) in enumerate(fb):
                k = 0.0
                if pa is not None and pb is not None:
                    k += (0.22 * abs(pa - pb) + (0.35 if pa != pb else 0)) * apuro
                k += 0.10 * min(abs(a[0] - b[0]) for a in la for b in lb)
                if pegada and la[0][0] != lb[0][0]:
                    k += 3.0
                if len(la) == len(lb) == 1:
                    if ga[0].midi == gb[0].midi and la != lb:
                        k += 2.0
                    # dos notas seguidas en el mismo traste de cuerdas vecinas: se puede, pero incomoda
                    if la[0][1] == lb[0][1] > 0 and la[0][0] != lb[0][0]:
                        k += 0.12
                T[i, j] = k
        M = J[:, None] + T; atras.append(M.argmin(0)); J = M.min(0) + np.array([f[2] for f in fb])
    k = int(J.argmin()); camino = [k]
    for a in reversed(atras):
        k = int(a[k]); camino.append(k)
    for (g, f), k in zip(etapas, reversed(camino)):
        for n, (s, t) in zip(g, f[k][0]):
            n.cuerda, n.traste = s, t
    for a, b in zip(etapas, etapas[1:]):                               # ligado en otra cuerda no es ligado
        if len(a[0]) == len(b[0]) == 1 and b[0][0].cuerda != a[0][0].cuerda:
            b[0][0].ligada = b[0][0].slide = False
    fuera = set(map(id, malas)); notas[:] = [n for n in notas if id(n) not in fuera and n.cuerda >= 0]
    return malas
