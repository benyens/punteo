from __future__ import annotations
import argparse, base64, html, json, re, sys, time, warnings
from pathlib import Path
import numpy as np

warnings.filterwarnings("ignore")
AQUI = Path(__file__).parent


def segundos(t: str) -> float:
    """"2:31.5" o "151.5"."""
    try:
        r = 0.0
        for p in t.strip().split(":"):
            r = r * 60 + float(p)
        return r
    except ValueError:
        raise argparse.ArgumentTypeError(f"«{t}» no es un tiempo; escribe algo como 2:31")


def reloj(t: float) -> str:
    return f"{int(t // 60)}:{int(t % 60):02d}"


def argumentos(argv=None):
    p = argparse.ArgumentParser(prog="sacasolos", description="Saca la tab de un solo de guitarra desde un mp3.")
    p.add_argument("cancion", type=Path)
    p.add_argument("--desde", type=segundos, default=None, metavar="2:31", help="dónde parte el solo")
    p.add_argument("--hasta", type=segundos, default=None, metavar="3:05", help="dónde termina")
    p.add_argument("--modo", choices=["solo", "acordes"], default="solo", help="solo: una nota a la vez, con bends. acordes: riffs y bases")
    p.add_argument("--afinacion", default="auto", help='auto, estandar, eb, d, drop-d, drop-c... o las notas: "C G C F A D"')
    p.add_argument("--cejilla", type=int, default=0, metavar="TRASTE")
    p.add_argument("--canal", choices=["auto", "todo", "centro", "izq", "der"], default="auto",
                   help="dónde está el solo en el estéreo, si hay otra guitarra abajo")
    p.add_argument("--sumar", action="append", default=[], choices=["otras", "bajo", "piano"],
                   help="junta otra pista a la guitarra, cuando el separador mandó parte de ella ahí")
    p.add_argument("--calidad", choices=["mejor", "rapido"], default="mejor", help="modelo de separación (mejor: BS-Roformer, rapido: Demucs)")
    p.add_argument("--solo-el-pedazo", action="store_true", help="separa solo el tramo pedido: más rápido, pero adivina peor la afinación")
    p.add_argument("--ya-separada", action="store_true", help="el archivo ya es la guitarra sola")
    p.add_argument("--compas", type=int, metavar="N", help="beats por compás, si lo detectó mal (7, 5...)")
    p.add_argument("--bpm", type=float, help="tempo, si lo detectó mal")
    p.add_argument("--sensibilidad", type=float, default=1.0, metavar="X", help="más de 1 encuentra más púas, menos de 1 encuentra menos")
    p.add_argument("--salida", type=Path, help="carpeta de salida")
    p.add_argument("--titulo")
    return p.parse_args(argv)


def posibles_solos(guitarra, voz, sr) -> list[tuple[float, float]]:
    """Tramos sin voz donde la guitarra lleva una melodía clara y aguda."""
    from . import solo
    c = solo.curva_f0(guitarra, sr); n = int(c.t[-1]) + 1; k = np.minimum(c.t.astype(int), n - 1)
    alto = np.bincount(k, weights=np.nan_to_num(c.midi) > 60, minlength=n) / np.maximum(1, np.bincount(k, minlength=n))
    v = np.array([np.sqrt(np.mean(voz[i * sr:(i + 1) * sr] ** 2)) if i * sr < len(voz) else 0 for i in range(n)])
    calla = v < 0.12 * (np.percentile(v, 95) + 1e-6) if v.max() > 1e-3 else np.ones(n, bool)
    s = np.convolve((alto > 0.45) & calla, np.ones(7) / 7, "same") > 0.6; r = []; i = 0
    while i < n:
        j = i
        while j < n and s[j]:
            j += 1
        if j - i >= 8:
            r.append((float(max(0, i - 1)), float(min(n, j + 1))))
        i = max(j, i + 1)
    return r


def main(argv=None):
    a = argumentos(argv); t0 = time.time()
    if not a.cancion.exists():
        raise SystemExit(f"No existe {a.cancion}")
    from . import acordes, afinacion, digitacion, exportar, notas_modelo, ritmo, separar, solo
    from .audio import a_mp3, leer, remuestrear
    from .tipos import nombre
    SR = 44100; ini, fin = a.desde or 0.0, a.hasta
    if fin is not None and fin <= ini:
        raise SystemExit("--hasta tiene que ser mayor que --desde")
    corrido = 0.0                                                          # dónde parte el audio que tengo en memoria

    print("1/5  Separando pistas" if not a.ya_separada else "1/5  La guitarra ya viene separada")
    if a.ya_separada:
        pistas = None; gtr = leer(a.cancion, SR, mono=False); mezcla = gtr; bajo = bat = voz = None
    else:
        ped = a.solo_el_pedazo and (ini or fin)
        pistas = separar.separar(a.cancion, a.calidad, ini if ped else 0, fin if ped else None)
        corrido = ini if ped else 0.0
        gtr = leer(pistas["guitar"], SR, mono=False); mezcla = leer(a.cancion, SR, corrido, fin if ped else None, mono=False)
        PISTA = {"otras": "other", "bajo": "bass", "piano": "piano"}
        for k in a.sumar:
            gtr = gtr + leer(pistas[PISTA[k]], SR, mono=False)
        bajo, bat, voz = (leer(pistas[k], SR) for k in ("bass", "drums", "vocals"))
        if "bajo" in a.sumar:
            bajo = None
    total = len(gtr) / SR + corrido; fin = min(fin or total, total)
    if ini >= total - 1:
        raise SystemExit(f"La canción dura {reloj(total)}, no hay nada desde {reloj(ini)}")
    mono = gtr.mean(1)
    if np.sqrt(np.mean(mono ** 2)) < 1e-3:
        raise SystemExit("La pista de guitarra salió prácticamente en silencio: el separador no encontró guitarra en este archivo.")
    if a.desde is None and a.hasta is None and voz is not None and total > 60:
        s = posibles_solos(mono, voz, SR)
        if s:
            print("     Podría haber solos en: " + ", ".join(f"{reloj(x)} a {reloj(y)}" for x, y in s) + "  (usa --desde y --hasta)")

    print("2/5  Buscando la afinación")
    curva = solo.curva_f0(mono, SR, grave=32); cents, firme = solo.desvio_cents(curva)
    if a.afinacion == "auto":
        act = notas_modelo.activaciones(remuestrear(mono, SR, notas_modelo.SR), cents)
        todas = acordes.transcribir(act); linea = afinacion.linea_de_bajo(bajo, SR) if bajo is not None else None
        if linea is not None:
            linea = (linea[0], linea[1] - cents / 100)
        todas = afinacion.sin_intrusos(todas, linea, act)
        af = afinacion.deducir(todas, afinacion.nota_grave_del_bajo(linea) if linea is not None else None)
        print(f"     {af.nombre}, confianza {af.confianza}: {af.motivo}")
    else:
        af = afinacion.por_clave(a.afinacion); print(f"     {af.nombre} (indicada por ti)")
    if abs(cents) >= 8:
        print(f"     La grabación está {abs(cents):.0f} cents {'abajo' if cents < 0 else 'arriba'} de La 440")

    print("3/5  Sacando las notas")
    corta = lambda x: x[int((ini - corrido) * SR):int((fin - corrido) * SR)]
    g = corta(gtr); rms = lambda x: float(np.sqrt(np.mean(np.square(x))))
    if pistas and rms(g) < 0.12 * rms(corta(mezcla)):
        nivel = {k: rms(corta(leer(pistas[PISTA[k]], SR, mono=False))) for k in PISTA if k not in a.sumar}
        k = max(nivel, key=nivel.get, default=None)
        print("     Ojo: en este tramo casi no quedó guitarra en su pista." +
              (f" Puede haberse ido a otra; prueba con --sumar {k}" if k and nivel[k] > 2 * rms(g) else ""))
    canal, x = separar.elegir_canal(g, SR, "todo" if a.canal == "auto" and a.modo == "acordes" else a.canal)
    if canal != "todo":
        print("     Uso solo " + {"centro": "el centro del estéreo", "izq": "el lado izquierdo", "der": "el lado derecho"}[canal])
    if a.modo == "solo":
        cf = solo.curva_f0(x, SR, grave=af.cuerdas[0] - 1); c2, f2 = solo.desvio_cents(cf)
        if f2 > 0.45 and abs(c2 - cents) < 25:
            cents = c2
        notas, _, _ = solo.transcribir(x, SR, cents=cents, umbral_pua=0.80 / max(0.3, a.sensibilidad), grave=af.cuerdas[0] - 1)
    else:
        act = notas_modelo.activaciones(remuestrear(x, SR, notas_modelo.SR), cents)
        L = afinacion.linea_de_bajo(corta(bajo), SR) if bajo is not None else None
        notas = acordes.transcribir(act, umbral_ataque=0.5 / max(0.3, a.sensibilidad), grave=af.cuerdas[0])
        notas = afinacion.sin_intrusos(notas, (L[0], L[1] - cents / 100) if L else None, act)
    malas = digitacion.digitar(notas, af.cuerdas, solo=a.modo == "solo", cejilla=a.cejilla)
    if not notas:
        raise SystemExit("No encontré notas en ese tramo. Revisa los tiempos, o prueba con --sensibilidad 1.4")
    b = sum(n.bend > 0 for n in notas)
    print(f"     {len(notas)} notas" + (f", {b} con bend" if b else "") + (f"; {len(malas)} no caben en el mástil y quedaron fuera" if malas else ""))

    print("4/5  Buscando el pulso")
    pulso = ritmo.detectar(corta(mezcla), SR, a.compas, a.bpm, corta(bat) if bat is not None else None)
    beats = ritmo.cuantizar(notas, pulso); print(f"     {pulso.bpm:.0f} bpm ({pulso.fuente})")

    print("5/5  Escribiendo archivos")
    nom = a.titulo or a.cancion.stem.replace("_", " "); parcial = a.desde is not None or a.hasta is not None
    limpio = re.sub(r"[^\w .-]", "", nom).strip() or "solo"
    d = a.salida or Path.cwd() / (limpio + (f" {reloj(ini).replace(':', '.')}-{reloj(fin).replace(':', '.')}" if parcial else ""))
    d.mkdir(parents=True, exist_ok=True)
    detalle = f"La grabación está {abs(cents):.0f} cents {'abajo' if cents < 0 else 'arriba'} de La 440." if abs(cents) >= 8 else ""
    if af.confianza in ("media", "baja"):
        detalle = f"Afinación por confirmar: {af.motivo}. " + detalle
    exportar.a_gp5(d / "solo.gp5", beats, pulso, [c + a.cejilla for c in af.cuerdas], notas, nom)
    exportar.a_midi(d / "solo.mid", notas, pulso)
    (d / "solo.txt").write_text(exportar.a_texto(beats, pulso, af.cuerdas, notas,
                                f"{nom}\n{af.nombre}, {pulso.bpm:.0f} bpm" + (f"\n{detalle}" if detalle else "")), encoding="utf-8")
    audio = {"guitarra": ("Solo la guitarra", a_mp3(np.stack([x, x], 1) if canal != "todo" else g, SR))}
    if pistas:
        resto = sum(corta(leer(pistas[k], SR, mono=False)) for k in ("bass", "drums", "vocals", "piano", "other")
                    if k not in [PISTA[q] for q in a.sumar])
        audio = {"cancion": ("Canción", a_mp3(corta(mezcla), SR)), **audio, "sin": ("Sin guitarra", a_mp3(resto, SR))}
    (d / "solo.html").write_text(pagina(nom, af, a.cejilla, detalle, notas, pulso, audio, (fin - ini), ini), encoding="utf-8")
    print(f"\nListo en {time.time() - t0:.0f} s: {d}\n  solo.html  reproductor con cámara lenta (ábrelo en el navegador)\n"
          "  solo.gp5   Guitar Pro, TuxGuitar, Songsterr\n  solo.mid   MIDI con bends\n  solo.txt   tab en texto")


def pagina(titulo, af, cejilla, detalle, notas, pulso, audio, dur, desde) -> str:
    from .tipos import nombre
    r = lambda v: round(float(v), 3); ult = float(dur)
    datos = dict(titulo=titulo, afinacion=af.nombre + (f", cejilla en {cejilla}" if cejilla else ""), detalle=detalle, dur=r(dur), desde=r(desde),
                 cuerdas=[nombre(c, False) for c in af.cuerdas],
                 beats=[r(b) for b in pulso.beats if -0.01 <= b < ult], unos=[r(max(0, pulso.beats[i])) for i in pulso.uno if pulso.beats[i] < ult],
                 notas=[dict(a=r(n.ini), b=r(n.fin), c=n.cuerda, t=n.traste, m=n.midi, d=n.bend, k=n.curva if n.bend else None, v=int(n.vibrato),
                             l=int(n.ligada), s=int(n.slide), f=round(n.fuerza, 2)) for n in notas],
                 pistas={k: dict(nombre=t, b64=base64.b64encode(b).decode()) for k, (t, b) in audio.items()})
    h = (AQUI / "reproductor.html").read_text(encoding="utf-8")
    h = h.replace("__FUENTE__", base64.b64encode((AQUI / "modelos" / "archivo.woff2").read_bytes()).decode()).replace("__TITULO__", html.escape(titulo))
    return h.replace("__DATOS__", json.dumps(datos, ensure_ascii=False, separators=(",", ":")).replace("</", "<\\/"))


if __name__ == "__main__":
    sys.exit(main())
