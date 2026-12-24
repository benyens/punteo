"""Guitar Pro (.gp5), MIDI y tab en texto."""
from __future__ import annotations
from fractions import Fraction as F
import numpy as np

from .ritmo import Beat, Pulso
from .tipos import Nota, nombre

# duración en negras -> (figura, puntillo, tresillo)
FIGURAS = {F(4): (1, 0, 0), F(3): (2, 1, 0), F(2): (2, 0, 0), F(3, 2): (4, 1, 0), F(1): (4, 0, 0), F(3, 4): (8, 1, 0),
           F(1, 2): (8, 0, 0), F(3, 8): (16, 1, 0), F(1, 4): (16, 0, 0), F(1, 8): (32, 0, 0),
           F(2, 3): (4, 0, 1), F(1, 3): (8, 0, 1), F(1, 6): (16, 0, 1)}


def _partir(d: F) -> list[F]:
    r = []
    while d > 0:
        k = d if d in FIGURAS else max(f for f in FIGURAS if f < d and (d - f).denominator <= d.denominator)
        r.append(k); d -= k
    return r


def compases(beats: list[Beat], p: Pulso) -> list[list[tuple[F, list[Nota], bool]]]:
    """Por compás: lista de (duración, notas, viene ligada de antes). Junta los beats enteros sostenidos."""
    lim = [*p.uno.tolist(), len(beats)]; lim = [x for i, x in enumerate(lim) if i == 0 or x > lim[i - 1]]
    res = []
    for a, b in zip(lim, lim[1:]):
        c = []
        for k in range(a, min(b, len(beats))):
            for e in beats[k].eventos:
                d = F(e.largo, beats[k].division)
                junta = c and d == 1 and c[-1][0].denominator == 1 and c[-1][0] < 4 and (
                    (e.sigue and c[-1][1] is e.notas) or (not e.notas and not c[-1][1]))
                if junta:
                    c[-1] = (c[-1][0] + 1, c[-1][1], c[-1][2])
                else:
                    c.append((d, e.notas, e.sigue))
        res.append([(q, n, s or i > 0 and bool(n)) for d, n, s in c for i, q in enumerate(_partir(d))])
    return res


def a_gp5(ruta, beats, p: Pulso, cuerdas, notas: list[Nota], titulo="", artista="", nombre_pista="Guitarra solista"):
    import guitarpro as gp
    from guitarpro import models as m
    s = m.Song(); s.title = titulo; s.artist = artista; s.tempo = int(round(p.bpm))
    s.measureHeaders = []; t = s.tracks[0]; t.name = nombre_pista; t.measures = []
    t.strings = [m.GuitarString(i + 1, v) for i, v in enumerate(reversed(cuerdas))]; t.fretCount = 24
    t.channel.instrument = 29                                              # overdriven guitar
    sig = {id(a): b for a, b in zip(notas, notas[1:])}; N = len(cuerdas); ini = m.Duration.quarterTime
    for i, c in enumerate(compases(beats, p)):
        h = m.MeasureHeader(number=i + 1, start=ini)
        h.timeSignature = m.TimeSignature(int(sum(q[0] for q in c)), m.Duration(4)); s.measureHeaders.append(h); ini += h.length
        med = m.Measure(t, h); t.measures.append(med); v = med.voices[0]
        for d, ns, sigue in c:
            fig, punto, tres = FIGURAS[d]
            b = m.Beat(v, duration=m.Duration(fig, bool(punto), m.Tuplet(3, 2) if tres else m.Tuplet()),
                       status=m.BeatStatus.normal if ns else m.BeatStatus.rest)
            for n in ns:
                e = m.NoteEffect(vibrato=n.vibrato)
                if n.bend and not sigue:
                    e.bend = _bend(m, n)
                prox = sig.get(id(n))
                if prox is not None and prox.cuerda == n.cuerda and not sigue:
                    if prox.ligada:
                        e.hammer = True
                    elif prox.slide:
                        e.slides = [m.SlideType.legatoSlideTo]
                b.notes.append(m.Note(b, value=n.traste, string=N - n.cuerda, effect=e,
                                      type=m.NoteType.tie if sigue else m.NoteType.normal,
                                      velocity=95))
            v.beats.append(b)
        if not v.beats:
            v.beats.append(m.Beat(v, status=m.BeatStatus.rest))
    gp.write(s, str(ruta), version=(5, 1, 0))


def _suelta(n: Nota) -> bool:
    return bool(n.curva) and n.curva[-1][1] < 0.4 * n.bend


def _bend(m, n: Nota):
    k = int(round(n.bend * 2)); suelta = _suelta(n)                        # Guitar Pro cuenta en cuartos de tono
    if n.curva and n.dur > 0:
        t = np.array([q[0] for q in n.curva]) / n.dur; v = np.array([q[1] for q in n.curva])
        llega = float(t[np.argmax(v >= 0.9 * v.max())]); llega = min(max(1, round(llega * 12)), 11)
        parte = float(t[np.argmax(v > 0.15 * v.max())]); parte = min(max(0, round(parte * 12)), llega - 1)
    else:
        parte, llega = 0, 6
    pts = [m.BendPoint(0, 0)] + ([m.BendPoint(parte, 0)] if parte and not suelta else []) + [m.BendPoint(llega, k)]
    if suelta:
        baja = min(max(llega + 1, round(float(t[len(v) - 1 - np.argmax(v[::-1] >= 0.9 * v.max())]) * 12)), 11)
        if baja > llega:
            pts.append(m.BendPoint(baja, k))
        pts.append(m.BendPoint(12, 0))
    elif llega < 12:
        pts.append(m.BendPoint(12, k))
    return m.BendEffect(type=m.BendType.bendRelease if suelta else m.BendType.bend, value=k * 25, points=pts)


def a_midi(ruta, notas: list[Nota], p: Pulso, cents: float = 0.0):
    """Tal como se tocó (sin cuantizar), con la grilla del DAW calzada a los beats reales y los bends como pitch bend."""
    import mido
    TPB, RANGO = 480, 12; mid = mido.MidiFile(ticks_per_beat=TPB); tr = mido.MidiTrack(); mid.tracks.append(tr); ev = []
    tick = lambda s: int(round(float(np.interp(s, p.beats, np.arange(len(p.beats)))) * TPB))
    per = np.diff(p.beats); ev += [(i * TPB, 0, mido.MetaMessage("set_tempo", tempo=int(x * 1e6))) for i, x in enumerate(per)]
    tr.append(mido.Message("program_change", program=29))
    for c, v in ((101, 0), (100, 0), (6, RANGO), (38, 0)):
        tr.append(mido.Message("control_change", control=c, value=v))
    rueda = lambda st: int(np.clip(round(st / RANGO * 8191), -8192, 8191))
    for n in notas:
        a, b = tick(n.ini), max(tick(n.fin), tick(n.ini) + 10)
        ev += [(a, 3, mido.Message("note_on", note=n.midi, velocity=int(55 + 60 * min(1, n.fuerza)))),
               (b, 1, mido.Message("note_off", note=n.midi))]
        if n.bend:
            t = np.array([q[0] for q in n.curva]); v = np.array([q[1] for q in n.curva])
            for s in np.arange(0, n.dur, 0.012):
                ev.append((tick(n.ini + s), 2, mido.Message("pitchwheel", pitch=rueda(float(np.interp(s, t, v))))))
            ev.append((b, 2, mido.Message("pitchwheel", pitch=0)))
    ev.sort(key=lambda e: (e[0], e[1])); antes = 0
    for t, _, msg in ev:
        tr.append(msg.copy(time=max(0, t - antes))); antes = max(t, antes)
    mid.save(str(ruta))


def simbolo(n: Nota) -> str:
    t = str(n.traste)
    if n.bend:
        t += f"b{n.traste + int(round(n.bend))}" + ("r" if _suelta(n) else "")
    return t + ("~" if n.vibrato else "")


def a_texto(beats, p: Pulso, cuerdas, notas: list[Nota], encabezado: str = "", ancho: int = 96) -> str:
    ant = {id(b): a for a, b in zip(notas, notas[1:])}; N = len(cuerdas); bloques = []
    lim = [*p.uno.tolist(), len(beats)]
    for a, b in zip(lim, lim[1:]):
        if b <= a:
            continue
        fila = ["-"] * N
        for k in range(a, b):
            for e in beats[k].eventos:
                celda = [""] * N
                if e.notas and not e.sigue:
                    for n in e.notas:
                        pre = ""; x = ant.get(id(n))
                        if x is not None and x.cuerda == n.cuerda:
                            pre = ("h" if n.midi > x.midi else "p") if n.ligada else ("/" if n.midi > x.midi else "\\") if n.slide else ""
                        celda[n.cuerda] = pre + simbolo(n)
                largo = max([len(c) for c in celda] + [0]); w = max(largo + 1, int(round(8 * e.largo / beats[k].division)))
                for s in range(N):
                    fila[s] += celda[s].ljust(w, "-")
        bloques.append(fila)
    etiqueta = [nombre(c, False).ljust(2) for c in cuerdas]; sal = [encabezado] if encabezado else []; linea = [""] * N; num = primero = 1
    def cerrar():
        if linea[0]:
            sal.append(f"\n   {primero}\n" + "\n".join(etiqueta[s] + "|" + linea[s] for s in range(N - 1, -1, -1)))
    for i, f in enumerate(bloques, 1):
        if linea[0] and len(linea[0]) + len(f[0]) > ancho:
            cerrar(); linea = [""] * N; primero = i
        for s in range(N):
            linea[s] += f[s] + "|"
    cerrar()
    return "\n".join(sal) + "\n\nh hammer-on · p pull-off · / \\ slide · 7b9 bend de un tono · r suelta el bend · ~ vibrato\n"
