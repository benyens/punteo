"""Entrena `nucleo/modelos/cuerdas.onnx`, la red que oye varias cuerdas a la vez.

Parte del espectro que ya calcula Basic Pitch y dice, 86 veces por segundo, cuáles de 61 notas (Mi 1 a Mi 6) suenan y
cuáles parten. Aprende de GuitarSet: seis guitarristas con cada nota anotada. Como son grabaciones acústicas y limpias,
cada una se repite ensuciada al azar: distorsión, afinación más grave, notas dobles paralelas, parlante, reverb y ruido.
Lo que no tiene ninguna acústica (palm mute, bends de una eléctrica, 7 y 8 cuerdas) lo pone `sintetica.py`.

    pip install torch onnx onnxruntime librosa soundfile scipy numba
    python cuerdas.py preparar guitarset/ datos/     # guitarset/ con *_mic.wav y *.jams; datos/ ocupa unos 12 GB
    python cuerdas.py entrenar datos/ red.pt
    python cuerdas.py exportar red.pt ../nucleo/modelos/cuerdas.onnx
"""

import json
import sys
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import librosa
import numpy as np
import onnx
import onnxruntime as ort
import soundfile as sf
import torch
import torch.nn as nn
import torch.nn.functional as F
from scipy.signal import butter, fftconvolve, resample_poly, sosfilt

import sintetica

BASIC_PITCH = Path(__file__).parent / "../nucleo/modelos/basic_pitch.onnx"
# Los guitarristas 4 y 5 no se tocan: con uno se eligen los umbrales y con el otro se mide
GUITARRISTAS = ("00", "01", "02", "03")
VARIANTES = 6
SINTETICAS = 1000

SR = 44100
SR_RED = 22050
SALTO, VENTANA, CUADROS, BORDE = 256, 43844, 172, 15
UTIL = CUADROS - 2 * BORDE
POR_SEGUNDO = SR_RED / SALTO
PRIMERA_NOTA = 28
TECLAS = 61
BINS = 309  # tres por semitono, desde La 0


# ---------------------------------------------------------------- espectro y etiquetas


class Espectro:
    """La entrada normalizada de Basic Pitch, en las mismas ventanas que usa la app."""

    def __init__(self):
        red = onnx.load(BASIC_PITCH)
        self.salida = next(o for n in red.graph.node for o in n.output if o.endswith("FusedBatchNormV33"))
        red.graph.output.append(onnx.helper.make_tensor_value_info(self.salida, onnx.TensorProto.FLOAT, None))
        opciones = ort.SessionOptions()
        opciones.intra_op_num_threads = opciones.inter_op_num_threads = 1
        self.sesion = ort.InferenceSession(red.SerializeToString(), opciones, providers=["CPUExecutionProvider"])

    def __call__(self, x):
        """`x`: mono a 22050 Hz. Devuelve (ventanas, cuadros, bins)."""
        ventanas = -(-max(1, -(-len(x) // SALTO)) // UTIL)
        con_borde = np.zeros(BORDE * SALTO + len(x) + VENTANA + UTIL * SALTO, np.float32)
        con_borde[BORDE * SALTO :][: len(x)] = x
        entrada = self.sesion.get_inputs()[0].name
        lotes = []
        for a in range(0, ventanas, 8):
            lote = [con_borde[v * UTIL * SALTO :][:VENTANA] for v in range(a, min(ventanas, a + 8))]
            [y] = self.sesion.run([self.salida], {entrada: np.stack(lote)[..., None]})
            lotes.append(y.reshape(len(lote), CUADROS, BINS))
        return np.concatenate(lotes)


def leer_notas(jams):
    """(inicio, fin, altura MIDI, si parte), en orden."""
    notas = [
        (d["time"], d["time"] + d["duration"], d["value"], 1)
        for a in json.loads(jams.read_text())["annotations"]
        if a["namespace"] == "note_midi"
        for d in a["data"]
    ]
    return np.array(sorted(notas))


def etiquetar(notas, ventanas):
    """Qué notas suenan y cuáles parten, en las mismas ventanas que el espectro. El ataque va difuminado: la
    anotación no es exacta al cuadro."""
    suena = np.zeros((ventanas * UTIL + 2 * BORDE + CUADROS, TECLAS), np.float32)
    parte = np.zeros_like(suena)
    for ini, fin, midi, parten in notas:
        tecla = round(float(midi)) - PRIMERA_NOTA
        if not 0 <= tecla < TECLAS:
            continue
        ini = ini * POR_SEGUNDO + BORDE
        q = round(ini)
        suena[q : round(max(ini + 2, fin * POR_SEGUNDO + BORDE)), tecla] = 1
        for corrido, valor in ((-1, 0.35), (0, 1), (1, 0.8), (2, 0.25)):
            if parten and 0 <= q + corrido < len(parte):
                parte[q + corrido, tecla] = max(parte[q + corrido, tecla], valor)
    cortar = lambda m: np.stack([m[v * UTIL :][:CUADROS] for v in range(ventanas)])
    return cortar(suena), cortar(parte)


# ---------------------------------------------------------------- ensuciar


def filtro(x, tipo, hz, sr=SR, orden=2):
    return sosfilt(butter(orden, hz, tipo, fs=sr, output="sos"), x)


def campana(x, hz, db, q):
    a = 10 ** (db / 40)
    w = 2 * np.pi * hz / SR
    alfa = np.sin(w) / 2 / q
    arriba = np.array([1 + alfa * a, -2 * np.cos(w), 1 - alfa * a])
    abajo = np.array([1 + alfa / a, -2 * np.cos(w), 1 - alfa / a])
    return sosfilt(np.r_[arriba / abajo[0], abajo / abajo[0]][None], x)


def log_uniforme(azar, a, b):
    return np.exp(azar.uniform(np.log(a), np.log(b)))


def amplificar(x, azar):
    """Un amplificador cualquiera: corta graves, satura una o dos veces y sale por un parlante."""
    ganancia = log_uniforme(azar, 1.5, 60)
    x = filtro(x / np.percentile(abs(x), 99.5), "hp", azar.uniform(60, 350), orden=1)
    if azar.random() < 0.4:
        x = campana(x, azar.uniform(500, 1200), azar.uniform(2, 9), 0.8)
    x = resample_poly(x, 4, 1)
    saturar = (np.tanh, lambda v: np.clip(v, -1, 1), lambda v: v / (1 + abs(v)))[azar.integers(3)]
    y = filtro(saturar(ganancia * x + azar.uniform(0, 0.35)), "hp", azar.uniform(40, 400), 4 * SR, 1)
    if azar.random() < 0.6:
        y = saturar(azar.uniform(1, 5) * y)
    y = resample_poly(y, 1, 4)
    limpia = azar.uniform(0, 0.35) if azar.random() < 0.3 else 0
    y = (1 - limpia) * y / np.percentile(abs(y), 99) + limpia * x[::4][: len(y)] / 2
    y = filtro(filtro(y, "hp", azar.uniform(60, 120)), "lp", azar.uniform(2800, 8000))
    for _ in range(azar.integers(1, 4)):
        y = campana(y, log_uniforme(azar, 120, 4000), azar.uniform(-9, 9), azar.uniform(0.5, 2))
    return y


def doblar(x, notas, azar):
    """Suma, por trozos, la misma línea a otra altura: terceras, cuartas, quintas, sextas y octavas paralelas."""
    distancia = int(azar.choice([3, 4, 5, 7, 8, 9, 12, -3, -4, -5]))
    otra = librosa.effects.pitch_shift(x, sr=SR, n_steps=distancia, bins_per_octave=12)
    volumen, trozos, t = np.zeros(len(x)), [], 0.0
    while t < len(x) / SR:
        desde = t + azar.uniform(0, 2)
        t = desde + azar.uniform(2, 8)
        trozos.append((desde, t))
        volumen[int(desde * SR) : int(t * SR)] = azar.uniform(0.6, 1.1)
    rampa = int(0.004 * SR)
    volumen = np.convolve(volumen, np.ones(rampa) / rampa, "same")
    agregadas = [
        (ini, min(fin, hasta), midi + distancia, parten)
        for ini, fin, midi, parten in notas
        for desde, hasta in trozos
        if desde - 0.01 <= ini < hasta - 0.03
    ]
    return x + volumen * otra[: len(x)], np.array(sorted([tuple(n) for n in notas] + agregadas))


def dar_espacio(x, azar):
    if azar.random() < 0.45:
        largo = int(azar.uniform(0.15, 1.2) * SR)
        cola = azar.standard_normal(largo) * np.exp(-6.9 * np.arange(largo) / largo)
        cola = filtro(cola, "lp", azar.uniform(1500, 7000), orden=1)
        cola /= np.sqrt((cola**2).sum())
        x = x + azar.uniform(0.05, 0.35) * fftconvolve(x, cola)[: len(x)]
    if azar.random() < 0.2:
        demora = int(azar.uniform(0.12, 0.45) * SR)
        volumen = azar.uniform(0.1, 0.35)
        seca, x = x, x.copy()
        for k in (1, 2):
            x[demora * k :] += volumen**k * seca[: -demora * k]
    return x


def colar_bateria(x, azar):
    """Los restos que deja la separación: golpes muy bajos, parejos."""
    ruido = azar.standard_normal(len(x))
    ruido = filtro(ruido, "bp", [azar.uniform(100, 2000), azar.uniform(4000, 12000)], orden=1)
    golpes = np.zeros(len(x))
    cada = int(azar.uniform(0.12, 0.5) * SR)
    golpes[azar.integers(cada) :: cada] = 1
    caida = np.exp(-np.arange(int(0.2 * SR)) / (azar.uniform(0.01, 0.06) * SR))
    return x + azar.uniform(0.002, 0.03) * ruido * (fftconvolve(golpes, caida)[: len(x)] + 0.05)


def terminar(x, azar):
    """Lo que le pasa a cualquier guitarra después del amplificador, hasta entrar a la red."""
    x = dar_espacio(x, azar)
    x = x / np.percentile(abs(x), 99.5) * azar.uniform(0.1, 0.6)
    if azar.random() < 0.5:
        x = colar_bateria(x, azar)
    return librosa.resample(x.astype(np.float32), orig_sr=SR, target_sr=SR_RED, res_type="soxr_hq")


def ensuciar(x, notas, azar, limpia):
    if not limpia and azar.random() < 0.35:
        x, notas = doblar(x, notas, azar)
    semitonos = 0
    if azar.random() < (0.25 if limpia else 0.55):
        semitonos = int(azar.choice([-1, -2, -3, -4, -5, -6, -7, -8, -10, 1, 2, 3]))
    # cambiar la velocidad baja también la caja de la guitarra, como en una barítona
    razon = 2 ** ((semitonos + azar.uniform(-0.06, 0.06)) / 12)
    x = librosa.resample(x, orig_sr=SR, target_sr=round(SR / razon), res_type="soxr_mq")
    notas = notas / [razon, razon, 1, 1] + [0, 0, semitonos, 0]
    if not limpia:
        x = amplificar(x, azar)
    elif azar.random() < 0.5:
        x = campana(x, log_uniforme(azar, 150, 4000), azar.uniform(-8, 8), 1)
    return terminar(x, azar), notas


def preparar_real(wav, variante, destino):
    x, sr = sf.read(wav, dtype="float32")
    assert sr == SR, f"{wav} no está a {SR} Hz"
    nombre = wav.name.removesuffix("_mic.wav")
    azar = np.random.default_rng([sum(map(ord, nombre)), variante, 7])
    notas = leer_notas(wav.with_name(nombre + ".jams"))
    guardar(destino / f"{nombre}_{variante}", *ensuciar(x if x.ndim == 1 else x.mean(1), notas, azar, variante == 0))


def preparar_sintetica(k, destino):
    azar = np.random.default_rng([k, 11])
    x, notas = sintetica.pieza(azar)
    if azar.random() < 0.8:
        x = amplificar(x, azar)
    if azar.random() < 0.3:
        otro = sintetica.bajo(azar, len(x) / SR)
        x = x / x.std() + azar.uniform(0.02, 0.12) * otro[: len(x)] / otro.std()
    guardar(destino / f"sintetica_{k:04}", terminar(x, azar), notas)


def guardar(ruta, x, notas):
    espectro = Espectro()(x)
    suena, parte = etiquetar(notas, len(espectro))
    np.savez(
        ruta.with_suffix(".npz"),
        espectro=espectro.astype(np.float16),
        suena=suena.astype(np.uint8),
        parte=(parte * 100).astype(np.uint8),
    )


def preparar(origen, destino):
    origen, destino = Path(origen), Path(destino)
    destino.mkdir(parents=True, exist_ok=True)
    wavs = [w for w in sorted(origen.rglob("*_mic.wav")) if w.name.startswith(GUITARRISTAS)]
    with ProcessPoolExecutor() as procesos:
        tareas = [procesos.submit(preparar_real, w, k, destino) for k in range(VARIANTES) for w in wavs]
        tareas += [procesos.submit(preparar_sintetica, k, destino) for k in range(SINTETICAS)]
        for tarea in tareas:
            tarea.result()
    # todo junto en disco: no cabe en memoria, y así se puede leer salteado
    piezas = sorted(destino.glob("*.npz"))
    total = sum(np.load(p)["suena"].shape[0] for p in piezas)
    formas = {"espectro": (np.float16, BINS), "suena": (np.uint8, TECLAS), "parte": (np.uint8, TECLAS)}
    for campo, (tipo, ancho) in formas.items():
        junto = np.lib.format.open_memmap(destino / f"{campo}.npy", "w+", tipo, (total, CUADROS, ancho))
        i = 0
        for pieza in piezas:
            trozo = np.load(pieza)[campo]
            junto[i : i + len(trozo)] = trozo
            i += len(trozo)
        junto.flush()


# ---------------------------------------------------------------- red


class Bloque(nn.Module):
    def __init__(self, canales, salto_tiempo, salto_altura):
        super().__init__()
        self.a = nn.Conv2d(
            canales,
            canales,
            (5, 3),
            padding=(2 * salto_tiempo, salto_altura),
            dilation=(salto_tiempo, salto_altura),
            groups=canales,
            bias=False,
        )
        self.b = nn.Conv2d(canales, canales * 3 // 2, 1)
        self.c = nn.Conv2d(canales * 3 // 2, canales, 1, bias=False)
        self.n = nn.BatchNorm2d(canales)
        self.m = nn.BatchNorm2d(canales)

    def forward(self, x):
        return x + self.m(self.c(F.relu(self.b(self.n(self.a(x))))))


class Red(nn.Module):
    # cada nota se mira junto a su octava de abajo y sus siete primeros armónicos, en tercios de semitono
    ARMONICOS = (-36, 0, 36, 57, 72, 84, 93, 101)
    # (salto en cuadros, salto en semitonos): 12 y 7 comparan con la octava y la quinta
    SALTOS = ((1, 1), (1, 12), (2, 2), (1, 7), (4, 1), (2, 12), (8, 1))

    def __init__(self, entrada=16, canales=40):
        super().__init__()
        self.e = nn.Sequential(
            nn.Conv2d(len(self.ARMONICOS), entrada, (3, 5), padding=(1, 2), bias=False),
            nn.BatchNorm2d(entrada),
            nn.ReLU(),
            nn.Conv2d(entrada, entrada, (3, 9), padding=(1, 4), groups=4, bias=False),
            nn.BatchNorm2d(entrada),
            nn.ReLU(),
        )
        self.j = nn.Sequential(
            nn.Conv2d(entrada, canales, (1, 3), stride=(1, 3), bias=False), nn.BatchNorm2d(canales), nn.ReLU()
        )
        self.b = nn.Sequential(*[Bloque(canales, *salto) for salto in self.SALTOS])
        self.s = nn.Conv2d(canales, 2, 1)
        nn.init.constant_(self.s.bias, -3.0)

    def forward(self, x):
        """(lote, cuadros, bins) -> (lote, [suena, parte], cuadros, teclas), sin la sigmoide."""
        primero, ancho = 3 * (PRIMERA_NOTA - 21), 3 * TECLAS
        x = F.pad(x, (36, 3 * 36))
        capas = [x[:, :, 36 + primero + a : 36 + primero + a + ancho] for a in self.ARMONICOS]
        return self.s(self.b(self.j(self.e(torch.stack(capas, 1)))))


def ecualizar(x, azar):
    """Una guitarra eléctrica casi no trae la fundamental de sus notas graves: la pastilla, el parlante y la mezcla la
    cortan. Se imita sobre el espectro, que está en decibeles y normalizado por ventana."""
    hz = 27.5 * 2 ** (np.arange(BINS) / 36)
    curvas = np.zeros((len(x), BINS), np.float32)
    for curva in curvas:
        if azar.random() < 0.5:
            orden, corte = azar.integers(1, 5), log_uniforme(azar, 60, 320)
            curva -= 10 * np.log10(1 + (corte / hz) ** (2 * orden))
        for _ in range(azar.integers(0, 3)):
            centro, ancho = azar.uniform(0, BINS), azar.uniform(12, 60)
            curva += azar.uniform(-12, 12) * np.exp(-(((np.arange(BINS) - centro) / ancho) ** 2))
        curva /= azar.uniform(60, 100)  # los decibeles que hay entre el piso y el máximo de la ventana
    piso, techo = x.amin((1, 2), keepdim=True), x.amax((1, 2), keepdim=True)
    y = torch.maximum(x + torch.from_numpy(curvas)[:, None] * (techo - piso), piso)
    return piso + (y - piso) * (techo - piso) / (y.amax((1, 2), keepdim=True) - piso).clamp(min=1e-3)


def entrenar(datos, salida, pasadas=2, paso=0.004, lote=8):
    espectro, suena, parte = (np.load(Path(datos) / f"{c}.npy", mmap_mode="r") for c in ("espectro", "suena", "parte"))
    red = Red().to(memory_format=torch.channels_last)
    promedio = {k: v.clone() for k, v in red.state_dict().items()}
    total = pasadas * len(espectro) // lote
    optimizador = torch.optim.AdamW(red.parameters(), lr=paso, weight_decay=0.01)
    ritmo = torch.optim.lr_scheduler.OneCycleLR(
        optimizador, paso, total_steps=total + 1, pct_start=0.15, div_factor=10, final_div_factor=100
    )
    azar = np.random.default_rng(0)
    orden = np.concatenate([azar.permutation(len(espectro)) for _ in range(pasadas)])
    adentro = slice(BORDE, -BORDE)
    leer = lambda m, i: torch.from_numpy(m[i].astype(np.float32))
    reciente = []
    for i in range(total):
        cuales = np.sort(orden[i * lote : (i + 1) * lote])
        x = ecualizar(leer(espectro, cuales), azar)
        if azar.random() < 0.5:
            parejo = torch.randn(len(cuales), 1, BINS // 3).repeat_interleave(3, 2)
            x = x + 0.1 * torch.randn(len(cuales), 1, BINS) + 0.1 * parejo
        y = red(x)[:, :, adentro]
        error_suena = F.binary_cross_entropy_with_logits(y[:, 0], leer(suena, cuales)[:, adentro])
        error_parte = F.binary_cross_entropy_with_logits(
            y[:, 1], leer(parte, cuales)[:, adentro] / 100, pos_weight=torch.tensor(3.0)
        )
        error = 20 * (error_suena + error_parte)
        optimizador.zero_grad()
        error.backward()
        nn.utils.clip_grad_norm_(red.parameters(), 1.0)
        optimizador.step()
        ritmo.step()
        inercia = min(0.999, (1 + i) / (10 + i))
        for k, v in red.state_dict().items():
            promedio[k] = promedio[k] * inercia + v * (1 - inercia) if v.dtype.is_floating_point else v
        reciente.append(error.item())
        if i % 200 == 199:
            print(f"{i + 1} de {total}: {np.mean(reciente[-200:]):.4f}", flush=True)
            torch.save(promedio, salida)
    torch.save(promedio, salida)


class ParaLaApp(nn.Module):
    def __init__(self, red):
        super().__init__()
        self.red = red

    def forward(self, x):
        y = torch.sigmoid(self.red(x))
        return y[:, 0], y[:, 1]


def exportar(pesos, destino):
    red = Red()
    red.load_state_dict(torch.load(pesos))
    nombres = ["espectro", "suena", "parte"]
    torch.onnx.export(
        ParaLaApp(red).eval(),
        (torch.randn(2, CUADROS, BINS),),
        destino,
        input_names=nombres[:1],
        output_names=nombres[1:],
        dynamic_axes={n: {0: "ventanas"} for n in nombres},
        opset_version=17,
        dynamo=False,
    )


if __name__ == "__main__":
    {"preparar": preparar, "entrenar": entrenar, "exportar": exportar}[sys.argv[1]](*sys.argv[2:])
