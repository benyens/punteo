"""Deducir la afinación de la guitarra.

Hay dos cosas distintas:
  1. Cuánto está corrida la grabación (cents). Se mide directo, es confiable.
  2. En qué notas están las cuerdas. No se puede medir: se deduce de la nota más grave que aparece
     (nadie toca más abajo que la sexta al aire) y de qué tan cómodos quedan los acordes. Mientras
     más canción se le dé, mejor: un solo agudo por sí solo no dice nada de la sexta cuerda."""
from __future__ import annotations
from dataclasses import dataclass, field
import numpy as np

from . import notas_modelo as nm
from .tipos import Nota, nombre

# de la más grave a la más aguda
AFINACIONES: dict[str, tuple[str, tuple[int, ...]]] = {
    "estandar": ("Estándar (E A D G B E)", (40, 45, 50, 55, 59, 64)),
    "eb": ("Medio tono abajo (Eb Ab Db Gb Bb Eb)", (39, 44, 49, 54, 58, 63)),
    "d": ("Un tono abajo (D G C F A D)", (38, 43, 48, 53, 57, 62)),
    "c#": ("Tono y medio abajo (C# F# B E G# C#)", (37, 42, 47, 52, 56, 61)),
    "c": ("Dos tonos abajo (C F Bb Eb G C)", (36, 41, 46, 51, 55, 60)),
    "b": ("Dos tonos y medio abajo (B E A D F# B)", (35, 40, 45, 50, 54, 59)),
    "drop-d": ("Drop D (D A D G B E)", (38, 45, 50, 55, 59, 64)),
    "drop-c#": ("Drop C# (C# G# C# F# A# D#)", (37, 44, 49, 54, 58, 63)),
    "drop-c": ("Drop C (C G C F A D)", (36, 43, 48, 53, 57, 62)),
    "drop-b": ("Drop B (B F# B E G# C#)", (35, 42, 47, 52, 56, 61)),
    "drop-a#": ("Drop A# (A# F A# D# G C)", (34, 41, 46, 51, 55, 60)),
    "7-cuerdas": ("7 cuerdas (B E A D G B E)", (35, 40, 45, 50, 55, 59, 64)),
    "7-drop-a": ("7 cuerdas drop A (A E A D G B E)", (33, 40, 45, 50, 55, 59, 64)),
    "7-bb": ("7 cuerdas medio tono abajo (Bb Eb Ab Db Gb Bb Eb)", (34, 39, 44, 49, 54, 58, 63)),
    "dadgad": ("DADGAD", (38, 45, 50, 55, 57, 62)),
    "sol-abierto": ("Sol abierto (D G D G B D)", (38, 43, 50, 55, 59, 62)),
    "re-abierto": ("Re abierto (D A D F# A D)", (38, 45, 50, 54, 57, 62)),
}
# qué tan común es cada una, para desempatar
PREVIA = {"estandar": 0.0, "eb": 1.1, "drop-d": 1.0, "d": 1.8, "drop-c#": 1.9, "drop-c": 1.9, "c#": 2.6, "c": 2.6,
          "b": 3.0, "drop-b": 2.5, "drop-a#": 3.0, "7-cuerdas": 2.4, "7-drop-a": 3.2, "7-bb": 3.4,
          "dadgad": 3.4, "sol-abierto": 3.4, "re-abierto": 3.6}


@dataclass
class Afinacion:
    clave: str
    nombre: str
    cuerdas: tuple[int, ...]
    confianza: str = "manual"                       # alta / media / baja / manual
    motivo: str = ""
    otras: list[tuple[str, float]] = field(default_factory=list)


def por_clave(txt: str) -> Afinacion:
    """Acepta una clave conocida ("eb", "drop-d") o las notas de grave a agudo ("C G C F A D")."""
    k = txt.strip().lower().replace(" ", "-")
    k = {"e": "estandar", "standard": "estandar", "std": "estandar", "dropd": "drop-d", "dropc": "drop-c", "d#": "eb",
         "drop-db": "drop-c#", "drop-bb": "drop-a#", "openg": "sol-abierto", "opend": "re-abierto"}.get(k, k)
    if k in AFINACIONES:
        return Afinacion(k, *AFINACIONES[k])
    semis = {"c": 0, "d": 2, "e": 4, "f": 5, "g": 7, "a": 9, "b": 11}
    partes = txt.replace("-", " ").replace(",", " ").split()
    if len(partes) in (6, 7, 8):
        try:
            pcs = [(semis[p[0].lower()] + p.count("#") - p[1:].count("b")) % 12 for p in partes]
            ref = {6: (40, 45, 50, 55, 59, 64), 7: (35, 40, 45, 50, 55, 59, 64), 8: (30, 35, 40, 45, 50, 55, 59, 64)}[len(partes)]
            c = tuple(min((pc + 12 * o for o in range(1, 8)), key=lambda m: abs(m - (r - 1))) for pc, r in zip(pcs, ref))
            if list(c) == sorted(c):
                return Afinacion("propia", " ".join(partes), c)
        except (KeyError, IndexError):
            pass
    raise SystemExit(f"No conozco la afinación «{txt}». Usa una de: {', '.join(AFINACIONES)}; o las notas, de grave a "
                     'aguda: "C G C F A D".')


def linea_de_bajo(x: np.ndarray, sr: int) -> tuple[np.ndarray, np.ndarray]:
    """Altura del bajo en el tiempo (nan = silencio). Se le entrega al detector al doble de velocidad
    para que un Mi grave de 41 Hz le caiga dentro de su rango."""
    from swift_f0 import SwiftF0
    from .audio import remuestrear
    r = SwiftF0().detect(remuestrear(x, sr, 8000), 16000)
    hz = np.asarray(r.pitch_hz) / 2; ok = np.asarray(r.confidence) > 0.6
    db = np.asarray(r.loudness_db); ok &= db > np.percentile(db, 95) - 30
    return np.asarray(r.timestamps) * 2, np.where(ok, 69 + 12 * np.log2(np.maximum(hz, 1) / 440), np.nan)


def nota_grave_del_bajo(linea) -> int | None:
    m = linea[1][np.isfinite(linea[1])]
    if len(m) < 60:
        return None
    k, q = np.unique(np.round(m).astype(int), return_counts=True); k = k[(q > 0.015 * len(m)) & (q >= 12)]
    return int(k.min()) if len(k) else None


def sin_intrusos(notas: list[Nota], linea=None, A=None) -> list[Nota]:
    """Saca graves que no son de la guitarra, porque una sola nota de más cambia la respuesta:
    el bajo que se cuela en la pista, y el zumbido una octava abajo que hace una quinta con distorsión."""
    res = []
    for n in notas:
        if n.midi < 45:
            junto = {o.midi - n.midi for o in notas if o.ini < n.fin - 0.02 and o.fin > n.ini + 0.02}
            if {12, 19} <= junto or ({12, 24} <= junto and n.midi < 40) or ({19, 24} <= junto and n.midi < 40):
                continue
            if A is not None and n.midi < 42:
                # ese zumbido casi no tiene ataque propio y su octava suena tanto como él
                a, b, q = int(n.ini * nm.FPS), int(n.fin * nm.FPS) + 1, n.midi - nm.MIDI0
                golpe = A.ataque[max(0, a - 3):a + 4, q].max(initial=0)
                octava = A.nota[a:b, q + 12].mean() / (A.nota[a:b, q].mean() + 1e-6)
                if golpe - 0.5 * octava < 0.45:
                    continue
            if linea is not None:
                w = linea[1][(linea[0] >= n.ini) & (linea[0] <= max(n.fin, n.ini + 0.05))]; w = w[np.isfinite(w)]
                if len(w) and np.mean(np.abs(w - n.midi) < 0.6) > 0.5:
                    continue
        res.append(n)
    return res


def _grupos(notas: list[Nota]) -> list[list[Nota]]:
    g: list[list[Nota]] = []
    for n in sorted(notas, key=lambda n: n.ini):
        if g and n.ini - g[-1][0].ini < 0.045:
            g[-1].append(n)
        else:
            g.append([n])
    return g


def _costo_acorde(alturas: tuple[int, ...], c: tuple[int, ...]) -> tuple[float, bool]:
    """Qué tan incómoda es la mejor forma de tocarlo, y si usa la cuerda más grave al aire."""
    mejor = (9.0, False)

    def prueba(i, usadas, trastes):
        nonlocal mejor
        if i == len(alturas):
            p = [t for t in trastes if t > 0]
            ancho = max(p) - min(p) if p else 0
            dedos = len(set(p)) if ancho == 0 else len(p)          # misma altura del mástil = cejilla
            costo = 0.45 * max(0, dedos - 1) + (0.5 * ancho if ancho <= 3 else 3 + ancho) + 0.03 * (max(p) if p else 0)
            if costo < mejor[0]:
                mejor = (costo, any(u == 0 and t == 0 for u, t in zip(usadas, trastes)))
            return
        for s in range(usadas[-1] + 1 if usadas else 0, len(c)):
            t = alturas[i] - c[s]
            if 0 <= t <= 22:
                prueba(i + 1, usadas + [s], trastes + [t])

    prueba(0, [], [])
    return mejor


def deducir(notas: list[Nota], bajo: int | None = None) -> Afinacion:
    """`notas`: todo lo que suena en la pista de guitarra (idealmente la canción entera)."""
    n = [x for x in notas if x.fuerza >= 0.35 and x.dur >= 0.06]
    if len(n) < 8:
        a = por_clave("estandar"); a.confianza = "baja"; a.motivo = "hay muy pocas notas para deducirla"
        return a
    m = np.array([x.midi for x in n]); peso = np.array([min(x.dur, 0.5) * x.fuerza for x in n]); total = peso.sum()
    # la más grave que se repite de verdad: una sola aparición puede ser un error o el bajo colándose
    hist = {k: (peso[m == k].sum(), int((m == k).sum())) for k in range(28, 65)}
    piso_n = max(3, 0.025 * len(n))
    graves = [k for k, (w, q) in hist.items() if q >= piso_n and w > 0.012 * total]
    mas_grave = min(graves) if graves else int(np.percentile(m, 2))
    frec = {}
    for g in _grupos(n):
        a = tuple(sorted({x.midi for x in g}))[:6]
        if len(a) >= 2:
            frec[a] = frec.get(a, 0) + 1
    comunes = sorted(frec.items(), key=lambda q: -q[1])[:40]; veces = sum(q for _, q in comunes) or 1

    puntos = {}
    for k, (_, c) in AFINACIONES.items():
        p = PREVIA[k]
        bajo_c = sum(hist[q][0] for q in graves if q < c[0]) / total
        p += min(12.0, 160 * bajo_c)                                       # notas imposibles
        if mas_grave < c[0]:
            p += 3 + 1.5 * (c[0] - mas_grave)
        # si la sexta está más abajo que todo lo que suena, no hay razón para creer que está ahí
        p += 0.9 * min(6, max(0, mas_grave - c[0]))
        # la sexta al aire suele ser de lo más tocado en una base
        p -= 3.0 * min(1.0, hist.get(c[0], (0, 0))[0] / total / 0.12)
        if comunes:
            costo = sum(_costo_acorde(a, c)[0] * q for a, q in comunes) / veces
            p += 1.6 * min(6.0, costo) * min(1.0, veces / 12)
        if bajo is not None:                                               # el bajo casi siempre baja igual
            igual = bajo + 12 - c[0]                                       # 0: misma cuerda grave
            p -= 1.0 if igual == 0 else 0.6 if igual == 2 and "drop" in k else 0
        puntos[k] = p
    orden = sorted(puntos, key=puntos.get); a, b = orden[0], orden[1]
    ventaja = puntos[b] - puntos[a]; r = Afinacion(a, *AFINACIONES[a])
    r.otras = [(k, round(puntos[k] - puntos[a], 1)) for k in orden[1:4]]
    al_aire = mas_grave == r.cuerdas[0]
    r.confianza = "alta" if al_aire and ventaja > 1.6 else "media" if al_aire or (ventaja > 1.6 and mas_grave - r.cuerdas[0] <= 2) else "baja"
    if al_aire:
        r.motivo = f"la nota más grave que se repite es {nombre(mas_grave)}, justo la {len(r.cuerdas)}ª al aire"
    else:
        r.motivo = (f"lo más grave que suena es {nombre(mas_grave)}, no se llega a oír la {len(r.cuerdas)}ª al aire "
                    f"({nombre(r.cuerdas[0])})")
    if r.confianza != "alta":
        r.motivo += f"; también podría ser {AFINACIONES[b][0]}"
    return r
