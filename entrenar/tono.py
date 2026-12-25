"""Entrena `nucleo/modelos/tono.onnx`: de cómo suena una guitarra, en qué están las perillas del ampli.

Hace sonar guitarras inventadas (`sintetica.py`), cada una con otras pastillas, por un ampli de tres bandas con las perillas
al azar, y aprende a leerlas de vuelta. El ampli es uno cualquiera: 5 no hace nada, y cada vez cambian un poco el parlante,
el lugar de cada banda y la manera de saturar. Lo que no se puede saber (si los agudos los puso la perilla o la pastilla) queda
como error, y ese error es el margen que muestra la app.

    pip install torch onnx librosa soundfile scipy numba
    python tono.py preparar datos.npz
    python tono.py entrenar datos.npz ../nucleo/modelos/tono.onnx   # y dice los márgenes, medidos en guitarras aparte
"""

import sys
from concurrent.futures import ProcessPoolExecutor

import numpy as np
import torch
import torch.nn as nn
import torch.nn.functional as F
from scipy.signal import fftconvolve, resample_poly, sosfilt

import sintetica
from cuerdas import colar_bateria, filtro, log_uniforme

SR = 44100
SR_RED = 22050
GUITARRAS = 1600
APARTE = 200
POR_GUITARRA = 4
VENTANA = 2048
BANDAS = 40
ZONAS = ((80, 200), (200, 400), (400, 800), (800, 1600), (1600, 3000), (3000, 5000), (5000, 8000))
PERILLAS = ("ganancia", "bajos", "medios", "agudos", "reverb")
HANN = np.hanning(VENTANA + 1)[:-1]


# ---------------------------------------------------------------- el ampli


def banda(tipo, hz, db=0.0, q=0.7, sr=SR):
    """Los filtros de un ecualizador: baja, alta (repisas), campana, pasaalto y pasabajo."""
    a = 10 ** (db / 40)
    w = 2 * np.pi * min(hz, 0.45 * sr) / sr
    c, alfa = np.cos(w), np.sin(w) / 2 / q
    r = 2 * np.sqrt(a) * alfa
    b, d = {
        "campana": ((1 + alfa * a, -2 * c, 1 - alfa * a), (1 + alfa / a, -2 * c, 1 - alfa / a)),
        "baja": (
            (a * ((a + 1) - (a - 1) * c + r), 2 * a * ((a - 1) - (a + 1) * c), a * ((a + 1) - (a - 1) * c - r)),
            ((a + 1) + (a - 1) * c + r, -2 * ((a - 1) + (a + 1) * c), (a + 1) + (a - 1) * c - r),
        ),
        "alta": (
            (a * ((a + 1) + (a - 1) * c + r), -2 * a * ((a - 1) + (a + 1) * c), a * ((a + 1) + (a - 1) * c - r)),
            ((a + 1) - (a - 1) * c + r, 2 * ((a - 1) - (a + 1) * c), (a + 1) - (a - 1) * c - r),
        ),
        "pasaalto": (((1 + c) / 2, -(1 + c), (1 + c) / 2), (1 + alfa, -2 * c, 1 - alfa)),
        "pasabajo": (((1 - c) / 2, 1 - c, (1 - c) / 2), (1 + alfa, -2 * c, 1 - alfa)),
    }[tipo]
    return np.r_[b, d] / d[0]


def pasar(x, *bandas):
    return sosfilt(np.array(bandas), x)


def fuerte(x):
    return np.percentile(abs(x), 99.5) + 1e-9


def ampli(x, ganancia, bajos, medios, agudos, azar):
    entre = azar.uniform
    # antes de saturar se sacan graves, más mientras más ganancia
    x = pasar(
        x / fuerte(x),
        banda("pasaalto", entre(60, 110) + 12 * ganancia * entre(0.5, 1.2)),
        banda("campana", entre(600, 900), entre(0, 0.7) * ganancia),
    )
    corrida, sr = entre(0, 0.3), 4 * SR
    y = np.tanh(resample_poly(x, 4, 1) * 10 ** ((5.2 * ganancia - 6) / 20) + corrida) - np.tanh(corrida)
    y = pasar(y, banda("pasaalto", entre(25, 60), sr=sr), banda("pasabajo", entre(7000, 14000), sr=sr))
    y = resample_poly(np.tanh(y * (1 + 0.35 * ganancia * entre(0.6, 1.3))), 1, 4)[: len(x)]
    y = pasar(
        y,
        banda("baja", entre(110, 180), (bajos - 5) * 2.4),
        banda("campana", entre(500, 850), (medios - 5) * 2.2, entre(0.5, 0.8)),
        banda("alta", entre(2000, 3200), (agudos - 5) * 2.4),
    )
    parlante = (
        banda("pasaalto", entre(65, 100)),
        banda("pasabajo", entre(4300, 6200), q=0.8),
        banda("pasabajo", entre(4800, 7500)),
        banda("campana", entre(95, 140), entre(0, 5), 1),
        banda("campana", entre(2000, 3300), entre(0, 6), 1),
        banda("campana", entre(350, 600), entre(-5, 1), 0.9),
    )
    return pasar(np.tanh(y / fuerte(y) * entre(0.2, 0.7)), *parlante)


def delay(x, ms, mezcla, vuelve):
    """`mezcla`: el volumen de la primera repetición respecto de la nota."""
    salida, eco, atras = x.copy(), x, int(ms * SR / 1000)
    while mezcla > 0.01:
        eco = pasar(np.r_[np.zeros(atras), eco][: len(x)], banda("pasabajo", 3500), banda("pasaalto", 150))
        salida += mezcla * eco
        mezcla *= vuelve
    return salida


def reverb(x, segundos, mezcla, azar):
    n = int(1.2 * segundos * SR)
    pieza = azar.standard_normal(n) * np.exp(-6.9 * np.arange(n) / SR / segundos)
    pieza[: int(azar.uniform(0, 0.03) * SR)] = 0
    pieza = pasar(pieza, banda("pasabajo", azar.uniform(2500, 7000)), banda("pasaalto", 200))
    return x + mezcla * fftconvolve(x, pieza / np.sqrt((pieza**2).sum()))[: len(x)]


# ---------------------------------------------------------------- lo que ve la red (igual que `tono.rs`)


def bandas_mel():
    hz = np.fft.rfftfreq(VENTANA, 1 / SR_RED)
    mel = lambda f: 2595 * np.log10(1 + f / 700)
    orillas = 700 * (10 ** (np.linspace(mel(60), mel(10500), BANDAS + 2) / 2595) - 1)
    pesos = np.array([np.clip(np.minimum((hz - a) / (b - a), (c - hz) / (c - b)), 0, None) for a, b, c in zip(orillas, orillas[1:], orillas[2:])])
    return pesos / pesos.sum(1, keepdims=True)


MEL = bandas_mel()


def magnitudes(x, salto):
    return abs(np.fft.rfft(np.lib.stride_tricks.sliding_window_view(x, VENTANA)[::salto] * HANN, axis=1))


def rasgos(x, alturas):
    cuadros = magnitudes(x, 512)
    volumen = 10 * np.log10((cuadros**2).sum(1) + 1e-12)
    suenan = volumen > np.percentile(volumen, 95) - 22
    cuadros, volumen = cuadros[suenan], volumen[suenan]
    energia = cuadros**2 @ MEL.T
    db = 10 * np.log10(energia + 1e-12) - 10 * np.log10(energia.sum(1) + 1e-12)[:, None]
    db = np.maximum(db, -80)
    hz, relieve = np.fft.rfftfreq(VENTANA, 1 / SR_RED), []
    for desde, hasta in ZONAS:
        zona = np.sort(np.log(cuadros[:, (hz >= desde) & (hz < hasta)] + 1e-9), 1)
        relieve.append((zona[:, int(0.95 * zona.shape[1])] - zona[:, int(0.4 * zona.shape[1])]).mean() / 3)
    return np.r_[
        db.mean(0) / 20,
        db.std(0) / 10,
        relieve,
        (np.percentile(volumen, 95) - np.percentile(volumen, [75, 50, 25, 10])) / 10,
        abs(np.diff(volumen)).mean() / 3 if len(volumen) > 1 else 0,
        (np.mean(alturas) - 60) / 12,
        np.std(alturas) / 12,
        (np.percentile(alturas, 10) - 60) / 12,
    ]


SALTO = 256
POR_SEGUNDO = SR_RED / SALTO
LARGO = int(1.05 * POR_SEGUNDO)


def chocan(a, b):
    distancia = abs(a - b)
    return distancia < 1.5 or min(abs(distancia - d) for d in (12, 19, 24, 28, 31, 36)) < 0.8


def cola(x, notas):
    """Cuánto ha bajado cada nota (en décadas) a los 30, 90, 160, 260 y 400 ms de terminar, mientras otra no la tapa."""
    espectro = magnitudes(np.pad(x, (VENTANA // 2, VENTANA)), SALTO)[: len(x) // SALTO] ** 2
    notas = [n for n in notas if n[2] < 90 and round(n[0] * POR_SEGUNDO) + 8 < len(espectro)]
    restos = []
    for i, (ini, fin, altura, *_) in enumerate(notas):
        bins = [round(440 * 2 ** ((altura - 69) / 12) * h / SR_RED * VENTANA) for h in (1, 2, 3, 4)]
        suena = np.log10(sum(espectro[:, k - 1 : k + 2].sum(1) for k in bins) + 1e-12)
        q, hasta = round(ini * POR_SEGUNDO), round(fin * POR_SEGUNDO)
        resto = np.full(LARGO, np.nan)
        visto = suena[q : q + LARGO] - suena[q + 2 : max(q + 4, min(hasta, q + 12))].mean()
        resto[: len(visto)] = visto
        resto[: max(0, hasta + 3 - q)] = np.nan
        for j, (a, b, otra, *_) in enumerate(notas):
            if j != i and chocan(altura, otra) and b > ini and a < ini + 1.1:
                resto[max(0, round(a * POR_SEGUNDO) - q - 3) : max(0, round(b * POR_SEGUNDO) - q + 4)] = np.nan
        if np.isfinite(resto).any():
            restos.append(resto[np.flatnonzero(np.isfinite(resto))[0] :])
    medidas = []
    for despues in (0.03, 0.09, 0.16, 0.26, 0.4):
        k = int(despues * POR_SEGUNDO)
        quedan = np.concatenate([r[k : k + 4] for r in restos] or [np.zeros(0)])
        quedan = quedan[np.isfinite(quedan)]
        medidas += [np.median(quedan), np.percentile(quedan, 25)] if len(quedan) > 8 else [-3, -3]
    return medidas


# ---------------------------------------------------------------- datos


def inventar(k):
    azar = np.random.default_rng([k, 3])
    guitarra = sintetica.Guitarra(azar, 10.0)
    [sintetica.riff, sintetica.solo, sintetica.solo, sintetica.acordes][azar.integers(4)](guitarra, azar)
    x, notas = guitarra.sonar()
    if len(notas) < 8:
        return None
    # otra madera, otras pastillas
    x = pasar(
        x,
        banda("campana", log_uniforme(azar, 150, 5000), azar.uniform(-6, 6), 1),
        banda("alta", 2500, azar.uniform(-7, 7)),
        banda("baja", 200, azar.uniform(-5, 5)),
    )
    x += azar.uniform(0, 0.002) * x.std() * azar.standard_normal(len(x))
    ve, son = [], []
    for _ in range(POR_GUITARRA):
        perillas = [azar.uniform(0, 10), *np.clip(azar.normal(5, 2.4, 3), 0, 10)]
        y = ampli(x, *perillas, azar)
        cuanta = 10 ** (azar.uniform(-26, -4) / 20) if azar.random() < 0.6 else 0
        if cuanta:
            y = reverb(y, azar.uniform(0.4, 3), cuanta, azar)
        if azar.random() < 0.4:
            y = delay(y, azar.uniform(100, 600), azar.uniform(0.1, 0.5), azar.uniform(0.1, 0.6))
        y = y / fuerte(y)
        if azar.random() < 0.6:
            y = colar_bateria(y, azar)
        if azar.random() < 0.6:  # la mezcla del disco
            y = pasar(y, banda("campana", log_uniforme(azar, 100, 8000), azar.uniform(-4, 4)))
        if azar.random() < 0.3:
            y = np.tanh(y / y.std() * azar.uniform(0.2, 0.6))
        if azar.random() < 0.3:  # lo que recorta el mp3
            y = filtro(y, "lp", azar.uniform(6000, 10000))
        y = resample_poly(y / y.std(), 1, 2)
        ve.append(np.r_[rasgos(y, notas[:, 2]), cola(y, notas)])
        son.append([*perillas, 10 * cuanta / (1 + cuanta)])
    return np.array(ve, np.float32), np.array(son, np.float32), np.full(POR_GUITARRA, k)


def preparar(salida):
    with ProcessPoolExecutor() as procesos:
        partes = [p for p in procesos.map(inventar, range(GUITARRAS + APARTE), chunksize=4) if p]
    ve, son, de = (np.concatenate(p) for p in zip(*partes))
    np.savez(salida, ve=ve, son=son, de=de)


# ---------------------------------------------------------------- red


class Red(nn.Module):
    def __init__(self, ve, son, ancho=96):
        super().__init__()
        fijo = lambda v: nn.Parameter(torch.from_numpy(v), False)
        self.centro, self.escala = fijo(ve.mean(0)), fijo(ve.std(0) + 1e-3)
        self.centro_son, self.escala_son = fijo(son.mean(0)), fijo(son.std(0))
        self.capas = nn.Sequential(
            nn.Linear(ve.shape[1], ancho), nn.ReLU(), nn.Dropout(0.15),
            nn.Linear(ancho, ancho // 2), nn.ReLU(), nn.Dropout(0.15),
            nn.Linear(ancho // 2, son.shape[1]),
        )  # fmt: skip

    def forward(self, x):
        return self.capas(torch.clip((x - self.centro) / self.escala, -5, 5)) * self.escala_son + self.centro_son


def entrenar(ruta, destino, vueltas=120, lote=64):
    torch.manual_seed(0)
    azar, datos = np.random.default_rng(0), np.load(ruta)
    aparte = datos["de"] >= GUITARRAS
    ve, son = datos["ve"][~aparte], datos["son"][~aparte]
    red = Red(ve, son)
    ve, son = torch.from_numpy(ve), torch.from_numpy(son)
    optimizador = torch.optim.AdamW([p for p in red.parameters() if p.requires_grad], 0.003, weight_decay=0.05)
    lotes = len(ve) // lote
    ritmo = torch.optim.lr_scheduler.OneCycleLR(optimizador, 0.003, total_steps=vueltas * lotes + 1)
    for _ in range(vueltas):
        for i in np.array_split(azar.permutation(len(ve)), lotes):
            x = ve[i] + 0.1 * red.escala * torch.randn(len(i), ve.shape[1])
            error = F.smooth_l1_loss(red(x) / red.escala_son, son[i] / red.escala_son, beta=0.5)
            optimizador.zero_grad()
            error.backward()
            optimizador.step()
            ritmo.step()
    red.eval()
    with torch.no_grad():
        dice = np.clip(red(torch.from_numpy(datos["ve"][aparte])).numpy(), 0, 10)
    error, de_verdad = abs(dice - datos["son"][aparte]), datos["son"][aparte]
    al_ojo = abs(de_verdad - np.median(de_verdad, 0))
    for k, nombre in enumerate(PERILLAS):
        print(
            f"{nombre}: error medio {error[:, k].mean():.2f} (dejándola en el medio, {al_ojo[:, k].mean():.2f}); "
            f"margen de ocho de cada diez, {np.percentile(error[:, k], 80):.1f}"
        )
    torch.onnx.export(
        red, (torch.zeros(1, ve.shape[1]),), destino, input_names=["rasgos"], output_names=["perillas"],
        opset_version=17, dynamo=False,
    )  # fmt: skip


if __name__ == "__main__":
    {"preparar": preparar, "entrenar": entrenar}[sys.argv[1]](*sys.argv[2:])
