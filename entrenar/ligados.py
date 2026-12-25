"""Entrena `nucleo/modelos/ligados.onnx`: qué notas llevan púa, cuáles llegan ligadas y cuáles deslizando.

Son dos redes chicas. `Pua` mira 128 ms de espectro alrededor de un cambio de nota y dice si hubo un golpe de púa. `Paseo`
mira cuánto suena cada altura entre la nota anterior y la nueva, y dice si se pasó por el camino o se saltó. Aprenden de:

- líneas inventadas, donde se sabe cómo se tocó cada nota (`inventar`, con los amplificadores de `cuerdas.py`);
- los ejercicios de guitar_style_dataset (https://github.com/magcil/guitar_style_dataset), con sus partituras;
- 42 licks anotados nota por nota (https://github.com/agneyakerure/musi6201-guitar-playing-technique-detection).

El inicio de cada nota es el que oye el motor, con sus errores, porque así le va a llegar a la red en la app. Los pesos
que van en la app salieron de un borrador de este script, con los mismos datos y las mismas redes.

    pip install torch onnx librosa soundfile scipy numba
    cargo build --release -p nucleo --example escuchar
    python ligados.py preparar ejercicios/ partituras/ licks/ datos.npz   # ejercicios/*.flac, partituras/*.mscz, licks/{licks,answer}
    python ligados.py medir datos.npz                                     # cada lick, con redes que no lo vieron
    python ligados.py entrenar datos.npz ../nucleo/modelos/ligados.onnx
"""

import json
import re
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET
import zipfile
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import numpy as np
import soundfile as sf
import torch
import torch.nn as nn
import torch.nn.functional as F
from scipy.signal import fftconvolve, lfilter, resample_poly

from cuerdas import amplificar, campana, colar_bateria, dar_espacio, filtro, log_uniforme
from sintetica import ESCALAS, vibrar

SR = 44100
SR_RED = 22050
ESCUCHAR = Path(__file__).parent / "../target/release/examples/escuchar"
PUA, LIGADA, SLIDE, NO_SE_SABE = 0, 1, 2, -1
INVENTADAS = 1700
COPIAS = 8

# Los guardados son más anchos que lo que ve la red: al entrenar se corren al azar, porque el inicio nunca es exacto
BANDAS, ESCALONES = 40, 15
GOLPE = {"ventana": 512, "salto": 64, "antes": 32, "despues": 32, "ancho": 44, "corrido": 10}
PASEO = {"ventana": 1024, "salto": 128, "antes": 26, "despues": 18, "ancho": 36, "corrido": 4}


# ---------------------------------------------------------------- lo que ven las redes


def bandas():
    hz = np.fft.rfftfreq(GOLPE["ventana"], 1 / SR_RED)
    mel = lambda f: 2595 * np.log10(1 + f / 700)
    orillas = 700 * (10 ** (np.linspace(mel(60), mel(10500), BANDAS + 2) / 2595) - 1)
    pesos = np.zeros((BANDAS, len(hz)), np.float32)
    for peso, a, b, c in zip(pesos, orillas, orillas[1:], orillas[2:]):
        peso[:] = np.maximum(0, np.minimum((hz - a) / max(b - a, 1), (c - hz) / max(c - b, 1)))
        if peso.sum() < 1e-6:
            peso[np.argmin(abs(hz - b))] = 1
        peso /= peso.sum()
    return pesos


MEL = bandas()


def alrededor(x, t, ventana, salto, antes, despues, **_):
    """Magnitudes de los cuadros alrededor de `t`; el número `antes` va centrado en él."""
    desde = round(t * SR_RED) - antes * salto - ventana // 2
    tramo = np.zeros((antes + despues) * salto + ventana, np.float32)
    a, b = max(0, desde), min(len(x), desde + len(tramo))
    if b > a:
        tramo[a - desde : b - desde] = x[a:b]
    cuadros = np.lib.stride_tricks.sliding_window_view(tramo, ventana)[::salto][: antes + despues]
    return abs(np.fft.rfft(cuadros * np.hanning(ventana + 1)[:-1].astype(np.float32), axis=1))


def ver_golpe(x, t):
    db = 10 * np.log10(alrededor(x, t, **GOLPE) ** 2 @ MEL.T + 1e-12).T
    return (np.clip((db - db.max() + 70) / 70, 0, 1) * 255).astype(np.uint8)


def ver_paseo(x, t, de, a):
    espectro = alrededor(x, t, **PASEO).astype(np.float32)
    espectro = np.log(espectro + 1e-3 * espectro.max() + 1e-9)
    hz = 440 * 2 ** ((de + np.linspace(-0.2, 1.2, ESCALONES) * (a - de) - 69) / 12)
    suena, armonicos = np.zeros((ESCALONES, len(espectro))), 0
    for h in range(1, 17):
        if armonicos and hz.max() * h >= 5000:
            break
        k = hz * h / SR_RED * PASEO["ventana"]
        entero, resto = k.astype(int), k % 1
        suena += (espectro[:, entero] * (1 - resto) + espectro[:, entero + 1] * resto).T
        armonicos += 1
    suena = suena / armonicos
    suena -= suena.mean(0)
    return (np.clip((suena / (suena.std() + 1e-6) + 3) / 6, 0, 1) * 255).astype(np.uint8)


def mirar(x, notas):
    """`notas`: (inicio, altura, altura de la anterior)."""
    nada = np.zeros((ESCALONES, PASEO["antes"] + PASEO["despues"]), np.uint8)
    paseos = [ver_paseo(x, t, de, a) if de != a else nada for t, a, de in notas]
    return np.stack([ver_golpe(x, t) for t, *_ in notas]), np.stack(paseos)


# ---------------------------------------------------------------- líneas inventadas


def componer(azar, largo):
    """[inicio, duración, cuerda, altura, cómo], en una posición del mástil."""
    afinacion = (40, 45, 50, 55, 59, 64)
    paso = log_uniforme(azar, 0.075, 0.3)
    escala, raiz, posicion = ESCALAS[azar.integers(len(ESCALAS))], azar.integers(12), int(azar.integers(1, 15))
    con_pua = azar.choice([0.15, 0.35, 0.5, 0.7, 0.95])
    caja = {s: [f for f in range(posicion - 1, posicion + 5) if (afinacion[s] + f - raiz) % 12 in escala] for s in range(6)}
    caja = {s: trastes for s, trastes in caja.items() if len(trastes) > 1}
    cuerdas = sorted(caja)
    s = cuerdas[azar.integers(len(cuerdas))]
    f, t, notas = caja[s][0], azar.uniform(0.1, 0.5), []
    while t < largo - 0.4:
        dur, como = paso * azar.choice([1, 1, 1, 1, 1, 2, 2, 3, 4]), PUA
        if notas and azar.random() > con_pua and notas[-1][0] + notas[-1][1] > t - 0.01:
            destino = f + int(azar.choice([-7, -5, -4, -3, -2, -1, 1, 2, 3, 4, 5, 7]))
            if azar.random() >= 0.15:
                f, como = int(azar.choice([v for v in caja[s] if v != f])), LIGADA
            elif 0 <= destino <= 22:
                f, como = destino, SLIDE
        if como == PUA:
            if azar.random() < 0.4:
                s = cuerdas[int(np.clip(cuerdas.index(s) + azar.choice([-1, 1]), 0, len(cuerdas) - 1))]
            f = int(azar.choice(caja[s]))
        notas.append([t, dur, s, afinacion[s] + f, como])
        t += dur
        if azar.random() < 0.07:
            t += paso * azar.integers(1, 4)
    return notas


def golpe_de_cuerda(azar, vuelta, fuerza, punto):
    largo = int(vuelta)
    forma = np.convolve(azar.uniform(-1, 1, largo), np.ones(3) / 3, "same") * 0.6 + np.linspace(1, -1, largo) * 0.7
    golpe = forma - np.roll(forma, int(punto * vuelta))
    return fuerza * (golpe - golpe.mean())


def sonar(azar, notas, largo):
    """La púa apaga la cuerda, la suelta y suena a plástico. Un dedo apenas la golpea, y un slide la hace subir de a
    trastes."""
    n = int(largo * SR)
    total = np.zeros(n)
    pua, pastilla, opaca = azar.uniform(0.04, 0.35), azar.uniform(0.04, 0.3), azar.uniform(0.08, 0.45)
    dura_al_sonar, plastico = azar.uniform(1.5, 7), log_uniforme(azar, 0.02, 0.5)
    apaga, dedo, base = azar.uniform(0.002, 0.014), log_uniforme(azar, 0.04, 0.4), azar.uniform(0.4, 1)
    roce = azar.uniform(0, 0.35)

    def sumar(donde, desde, que):
        hasta = min(n, desde + len(que))
        donde[desde:hasta] += que[: hasta - desde]

    for cuerda in sorted({nota[2] for nota in notas}):
        altura, entrada, dura = np.full(n, 50.0), np.zeros(n), np.full(n, 0.05)
        propias = [nota for nota in notas if nota[2] == cuerda]
        for (t, dur, _, midi, como), siguiente in zip(propias, [*propias[1:], None]):
            a = int(t * SR)
            b = min(n, int((t + dur * (1 if azar.random() < 0.8 else azar.uniform(0.6, 1))) * SR))
            if siguiente and siguiente[4] != PUA:
                b = int(siguiente[0] * SR)
            demora = {PUA: 0.0005, LIGADA: azar.uniform(0.002, 0.008), SLIDE: azar.uniform(0.02, 0.12)}[como]
            q = max(0, a - int(demora * SR * (1 if como == SLIDE else 0.3)))
            avance = np.clip(np.arange(n - q) / SR / demora, 0, 1)
            antes = altura[q - 1] if como != PUA and q else midi
            curva = antes + (midi - antes) * (3 * avance**2 - 2 * avance**3)
            if como == SLIDE and azar.random() < 0.8:
                curva = np.where((avance > 0) & (avance < 1), np.round(curva), curva)
            altura[q:], dura[a:b], dura[b:] = curva, dura_al_sonar, 0.05
            vuelta = SR / (440 * 2 ** ((midi - 69) / 12))
            if como == PUA:
                dura[max(0, int(a - apaga * azar.uniform(0.5, 1.3) * SR)) : a] = 0.012
                fuerza = base * azar.uniform(0.6, 1)
                sumar(entrada, a, golpe_de_cuerda(azar, vuelta, fuerza, pua * azar.uniform(0.8, 1.2)))
                largo_clic = int(SR * azar.uniform(0.002, 0.008))
                clic = azar.standard_normal(largo_clic) * np.hanning(largo_clic) * plastico * fuerza * 0.4
                sumar(total, max(0, a - largo_clic // 2), lfilter([1, -0.9], [1], clic))
            elif como == LIGADA:
                fuerza = dedo * azar.uniform(0.5, 1.4) * base
                sumar(entrada, a, golpe_de_cuerda(azar, vuelta, fuerza, azar.uniform(0.02, 0.12)))
            else:
                sumar(total, a, 0.02 * roce * azar.standard_normal(int(demora * SR)))
        periodo = SR / (440 * 2 ** ((altura + azar.uniform(-0.05, 0.05) - 69) / 12))
        ganancia = 10 ** (-3 * periodo / SR / (dura * np.clip(2 ** ((52 - altura) / 24), 0.4, 1.6)))
        y, i = vibrar(periodo, entrada, ganancia, np.full(n, opaca)), np.arange(n)
        total += y - np.interp(i - pastilla * periodo, i, y)
    return total


def inventar(k, largo=14.0):
    azar = np.random.default_rng([k, 21])
    notas = componer(azar, largo)
    x = sonar(azar, notas, largo)
    x = dar_espacio(amplificar(x, azar) if azar.random() < 0.85 else x, azar)
    x = x / (np.percentile(abs(x), 99.5) + 1e-9)
    if azar.random() < 0.5:
        x = colar_bateria(x, azar)
    vistas = [
        # el motor pone el inicio de un slide a mitad de camino
        (max(0, t + azar.normal(0, 0.006) - (azar.uniform(0, 0.03) if como == SLIDE else 0)), midi, previa[3])
        for (t, _, _, midi, como), previa in zip(notas, [notas[0], *notas])
    ]
    golpes, paseos = mirar(resample_poly(x, 1, 2).astype(np.float32), vistas)
    como = np.array([nota[4] for nota in notas])
    return golpes[None], paseos[None], como, np.array([n[1] - n[2] for n in vistas]), "inventada"


# ---------------------------------------------------------------- grabaciones reales


def ensuciar(x, azar):
    """Otra guitarra y otro ampli, encima de los que ya trae, y lo que cuela la separación."""
    if azar.random() < 0.6:
        for _ in range(3):
            x = campana(x, log_uniforme(azar, 100, 8000), azar.uniform(-9, 9), 1)
    x = x / (x.std() + 1e-9)
    if azar.random() < 0.4:
        x = np.tanh(x * 10 ** azar.uniform(-0.3, 1.3))
    if azar.random() < 0.35:
        x = filtro(x, "lp", azar.uniform(2500, 7500))
    x = dar_espacio(x, azar)
    x = x / (np.percentile(abs(x), 99.5) + 1e-9)
    return colar_bateria(x, azar) if azar.random() < 0.6 else x


def oir(x):
    """Las notas que oye el motor de la app."""
    with tempfile.TemporaryDirectory() as carpeta:
        x.astype(np.float32).tofile(Path(carpeta) / "guitarra.f32")
        salida = subprocess.run([ESCUCHAR, carpeta, "0", str(len(x) / SR)], capture_output=True, check=True).stdout
    return json.loads(salida)["analisis"]["notas"]


def leer_partitura(mscz):
    """(altura, cuerda, si está dentro de un ligado, si lo empieza) de cada nota."""
    with zipfile.ZipFile(mscz) as z:
        arbol = ET.fromstring(z.read(next(n for n in z.namelist() if n.endswith(".mscx"))))
    pentagrama = next(s for s in arbol.iter("Staff") if s.find("Measure") is not None)
    notas, abiertos = [], 0
    for acorde in pentagrama.iter("Chord"):
        ligaduras = [s for s in acorde.findall("Spanner") if s.get("type") == "Slur"]
        empiezan = sum(s.find("next") is not None for s in ligaduras)
        nota = acorde.find("Note")
        notas.append((int(nota.findtext("pitch")), nota.findtext("string"), abiertos > 0, empiezan > 0))
        abiertos += empiezan - sum(s.find("prev") is not None for s in ligaduras)
    return notas


def como_se_toca(clase, partitura):
    """En los ejercicios de alternate picking (0) todo lleva púa; en legato y tapping (1 y 2), lo que no está ligado; en
    los de slide (7), una de cada dos."""
    for k, (_, cuerda, dentro, empieza) in enumerate(partitura):
        misma_cuerda = k > 0 and partitura[k - 1][1] == cuerda
        if clase == 7:
            yield SLIDE if k % 2 else PUA
        elif not dentro and not (clase == 2 and empieza):
            yield PUA
        else:
            # al entrar a una cuerda nueva dentro del ligado, no se sabe si la tocó la púa o el dedo
            yield LIGADA if misma_cuerda else NO_SE_SABE


def alinear(oidas, escritas):
    """Pares (oída, escrita) de la misma altura, en orden, y qué tan bien calzan."""
    n, m = len(oidas), len(escritas)
    puntos = np.zeros((n + 1, m + 1))
    puntos[:, 0], puntos[0] = -np.arange(n + 1), -np.arange(m + 1)
    juntar = lambda i, j: puntos[i - 1, j - 1] + (2 if oidas[i - 1] == escritas[j - 1] else -1.5)
    for i in range(1, n + 1):
        for j in range(1, m + 1):
            puntos[i, j] = max(juntar(i, j), puntos[i - 1, j] - 1, puntos[i, j - 1] - 1)
    pares, i, j = {}, n, m
    while i and j:
        if puntos[i, j] == juntar(i, j):
            if oidas[i - 1] == escritas[j - 1]:
                pares[i - 1] = j - 1
            i, j = i - 1, j - 1
        elif puntos[i, j] == puntos[i - 1, j] - 1:
            i -= 1
        else:
            j -= 1
    return puntos[n, m], pares


def etiquetar_ejercicio(archivo, notas, partituras):
    clase, ejercicio = int(archivo.stem.split("_")[1]), int(archivo.stem.split("_")[4])
    alturas = [n["midi"] for n in notas]
    como = [NO_SE_SABE] * len(notas)
    if clase in (5, 6):
        # se escribieron con una púa cada dos notas, pero en las grabaciones ninguna de las dos la lleva: lo tocan ligado
        # de ida y vuelta
        centro = np.median(alturas)
        for i in range(1, len(notas)):
            cerca = max(abs(alturas[i] - centro), abs(alturas[i - 1] - centro)) <= 9
            if cerca and 1 <= abs(alturas[i] - alturas[i - 1]) <= 5:
                como[i] = LIGADA
        return como
    partitura = partituras[clase, ejercicio]
    escrito = list(como_se_toca(clase, partitura))
    # cada toma está en otra parte del mástil
    _, pares = max((alinear(alturas, [n[0] + t for n in partitura]) for t in range(-24, 15)), key=lambda r: r[0])
    for i, j in pares.items():
        # una ligada se conoce por la nota de donde viene: también tiene que calzar
        if escrito[j] == PUA or pares.get(i - 1) == j - 1:
            como[i] = escrito[j]
    return como


def etiquetar_lick(notas, anotadas):
    """`anotadas`: altura, inicio, duración, pre-bend, bend, release, pull-off, hammer-on, slide (2: ahí termina)..."""
    for nota in notas:
        cerca = [
            a
            for a in anotadas
            if abs(a[1] - nota["ini"]) < 0.07 and min(abs(a[0] - nota["midi"]), abs(a[0] + max(a[3:5]) - nota["midi"])) < 0.6
        ]
        if not cerca:
            yield NO_SE_SABE
            continue
        a = min(cerca, key=lambda a: abs(a[1] - nota["ini"]))
        yield SLIDE if a[8] >= 2 else LIGADA if a[6] >= 2 or a[7] >= 2 else PUA


def grabada(archivo, anotacion):
    x, sr = sf.read(archivo, dtype="float32", always_2d=True)
    x = resample_poly(x.mean(1), SR, sr) if sr != SR else x.mean(1)
    notas = oir(x)
    es_lick = isinstance(anotacion, Path)
    como = list(
        etiquetar_lick(notas, np.loadtxt(anotacion, ndmin=2)) if es_lick else etiquetar_ejercicio(archivo, notas, anotacion)
    )
    cuales = [i for i in range(1, len(notas)) if como[i] != NO_SE_SABE]
    if not cuales:
        return None
    azar = np.random.default_rng(sum(map(ord, archivo.stem)))
    golpes, paseos = [], []
    for copia in range(COPIAS):
        v = 1 if copia == 0 or azar.random() < 0.4 else azar.choice([8 / 9, 17 / 18, 18 / 17, 9 / 8])
        y = resample_poly(x, round(153 / v), 153) if v != 1 else x
        y = resample_poly(ensuciar(y, azar) if copia else y, 1, 2).astype(np.float32)
        tono = 12 * np.log2(v)
        vistas = [(notas[i]["ini"] / v, notas[i]["midi"] + tono, notas[i - 1]["midi"] + tono) for i in cuales]
        golpe, paseo = mirar(y, vistas)
        golpes.append(golpe)
        paseos.append(paseo)
    saltos = np.array([notas[i]["midi"] - notas[i - 1]["midi"] for i in cuales])
    return np.stack(golpes), np.stack(paseos), np.array([como[i] for i in cuales]), saltos, archivo.stem


def preparar(ejercicios, partituras, licks, salida):
    escritas = {}
    for mscz in Path(partituras).rglob("*.mscz"):
        clase, ejercicio = re.search(r"lass_(\d)", str(mscz)), re.search(r"xercise_?(\d)", mscz.stem)
        if clase:
            escritas[int(clase[1]), int(ejercicio[1]) if ejercicio else 1] = leer_partitura(mscz)
    archivos = [a for a in sorted(Path(ejercicios).glob("class_*")) if a.stem.split("_")[1] in "012567"]
    respuestas = next(Path(licks).rglob("licks_esn"))
    with ProcessPoolExecutor() as procesos:
        tareas = [procesos.submit(inventar, k) for k in range(INVENTADAS)]
        tareas += [procesos.submit(grabada, a, escritas) for a in archivos]
        tareas += [
            procesos.submit(grabada, a, respuestas / f"{a.stem}.esn.answer") for a in sorted(Path(licks).rglob("lick_*.wav"))
            if (respuestas / f"{a.stem}.esn.answer").exists()
        ]
        partes = [t.result() for t in tareas]
    partes = [p for p in partes if p]
    todas = lambda k: np.concatenate([np.broadcast_to(p[k], (COPIAS, *p[k].shape[1:])) for p in partes], 1)
    np.savez(
        salida,
        golpes=todas(0),
        paseos=todas(1),
        como=np.concatenate([p[2] for p in partes]),
        saltos=np.concatenate([p[3] for p in partes]),
        de=np.concatenate([[p[4]] * len(p[2]) for p in partes]),
    )


# ---------------------------------------------------------------- redes


def capa(entra, sale, nucleo, juntar):
    borde = tuple(k // 2 for k in nucleo)
    return nn.Sequential(
        nn.Conv2d(entra, sale, nucleo, padding=borde, bias=False), nn.BatchNorm2d(sale), nn.ReLU(), nn.MaxPool2d(juntar)
    )


class Pua(nn.Sequential):
    def __init__(self):
        super().__init__(
            capa(1, 16, (3, 5), 2),
            capa(16, 32, (3, 3), 2),
            capa(32, 48, (3, 3), 2),
            nn.Dropout(0.25),
            nn.Flatten(),
            nn.Linear(48 * (BANDAS // 8) * (GOLPE["ancho"] // 8), 48),
            nn.ReLU(),
            nn.Dropout(0.4),
            nn.Linear(48, 1),
        )


class Paseo(nn.Sequential):
    def __init__(self):
        super().__init__(
            capa(1, 12, (3, 3), 2),
            capa(12, 24, (3, 3), 2),
            nn.Dropout(0.2),
            nn.Flatten(),
            nn.Linear(24 * (ESCALONES // 4) * (PASEO["ancho"] // 4), 24),
            nn.ReLU(),
            nn.Dropout(0.3),
            nn.Linear(24, 1),
        )


def recortar(vistas, copias, cuales, forma, azar=None):
    """Con `azar`, cada una corrida hasta 12 o 23 ms."""
    centro = forma["corrido"]
    corridos = azar.integers(centro - 4, centro + 5, len(cuales)) if azar else np.full(len(cuales), centro)
    x = np.stack([vistas[c, i][:, k : k + forma["ancho"]] for c, i, k in zip(copias, cuales, corridos)])
    x = x.astype(np.float32) / 255
    if azar:
        x = x * azar.uniform(0.85, 1.1, (len(x), 1, 1)) + azar.uniform(-0.06, 0.06, (len(x), 1, 1))
        for v in x[::3]:
            v[azar.integers(0, len(v)) :][: azar.integers(1, 7)] = 0
        x = np.clip(x, 0, 1).astype(np.float32)
    return torch.from_numpy(x[:, None])


def ajustar(red, vistas, forma, es, pesos, pasos, lote=512, paso=0.003):
    azar = np.random.default_rng(0)
    optimizador = torch.optim.AdamW(red.parameters(), paso, weight_decay=0.02)
    ritmo = torch.optim.lr_scheduler.OneCycleLR(optimizador, paso, total_steps=pasos + 1, pct_start=0.2)
    pesos, reciente = pesos / pesos.sum(), []
    for k in range(pasos):
        i = azar.choice(len(es), lote, p=pesos)
        x = recortar(vistas, azar.integers(0, COPIAS, lote), i, forma, azar)
        error = F.binary_cross_entropy_with_logits(red(x)[:, 0], torch.from_numpy(es[i] * 0.96 + 0.02).float())
        optimizador.zero_grad()
        error.backward()
        optimizador.step()
        ritmo.step()
        reciente.append(error.item())
        if k % 200 == 199:
            print(f"{k + 1} de {pasos}: {np.mean(reciente[-200:]):.4f}", flush=True)
    return red.eval()


def ajustar_las_dos(datos, sirven):
    """Cada fuente pesa lo suyo, y dentro de ella valen lo mismo las notas de una clase y las de la otra."""
    fuente = np.array([d.split("_")[0] for d in datos["de"]])

    def pesos(es, fuentes):
        total = np.zeros(len(es))
        for nombre, peso in fuentes.items():
            for clase in (False, True):
                cuales = sirven & (fuente == nombre) & (es == clase)
                if cuales.any():
                    total[cuales] = peso / cuales.sum()
        return total

    es_pua, es_slide = datos["como"] == PUA, datos["como"] == SLIDE
    pua = ajustar(Pua(), datos["golpes"], GOLPE, es_pua, pesos(es_pua, {"inventada": 0.7, "class": 0.2, "lick": 0.1}), 1100)
    con_paseo = {"inventada": 1, "class": 1, "lick": 0.15}
    paseo = ajustar(Paseo(), datos["paseos"], PASEO, es_slide, pesos(es_slide, con_paseo) * (datos["saltos"] != 0), 1500)
    return pua, paseo


def preguntar(red, vistas, cuales, forma):
    with torch.no_grad():
        x = recortar(vistas, np.zeros(len(cuales), int), cuales, forma)
        return torch.sigmoid(red(x))[:, 0].numpy()


def medir(ruta, partes=3):
    datos = dict(np.load(ruta))
    licks = np.unique([d for d in datos["de"] if d.startswith("lick")])
    np.random.default_rng(1).shuffle(licks)
    dice = np.full(len(datos["como"]), NO_SE_SABE)
    for parte in range(partes):
        aparte = np.isin(datos["de"], licks[parte::partes])
        pua, paseo = ajustar_las_dos(datos, ~aparte)
        i = np.flatnonzero(aparte & (datos["saltos"] != 0))
        salto = abs(datos["saltos"][i])
        # los mismos umbrales de `ligados.rs`
        sin_pua = preguntar(pua, datos["golpes"], i, GOLPE) < 0.5
        desliza = preguntar(paseo, datos["paseos"], i, PASEO) > np.where(salto > 2, 0.5, 0.85)
        dice[i] = np.where(sin_pua & desliza, SLIDE, np.where(sin_pua & (salto <= 5), LIGADA, PUA))
    vistas = dice != NO_SE_SABE
    for nombre, clase in (("ligadas", LIGADA), ("slides", SLIDE)):
        bien = (vistas & (dice == clase) & (datos["como"] == clase)).sum()
        oye, acierta = bien / (vistas & (datos["como"] == clase)).sum(), bien / max(1, (dice == clase).sum())
        print(f"{nombre}: oye {oye:.2f}, acierta {acierta:.2f}")


class ParaLaApp(nn.Module):
    def __init__(self, pua, paseo):
        super().__init__()
        self.pua, self.paseo = pua, paseo

    def forward(self, golpe, paseo):
        return torch.sigmoid(self.pua(golpe))[:, 0], torch.sigmoid(self.paseo(paseo))[:, 0]


def entrenar(ruta, destino):
    datos = dict(np.load(ruta))
    redes = ajustar_las_dos(datos, np.ones(len(datos["como"]), bool))
    nombres = ["golpe", "paseo", "pua", "desliza"]
    torch.onnx.export(
        ParaLaApp(*redes).eval(),
        (torch.zeros(2, 1, BANDAS, GOLPE["ancho"]), torch.zeros(2, 1, ESCALONES, PASEO["ancho"])),
        destino,
        input_names=nombres[:2],
        output_names=nombres[2:],
        dynamic_axes={n: {0: "notas"} for n in nombres},
        opset_version=17,
        dynamo=False,
    )


if __name__ == "__main__":
    {"preparar": preparar, "medir": medir, "entrenar": entrenar}[sys.argv[1]](*sys.argv[2:])
