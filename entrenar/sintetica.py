"""Guitarras eléctricas inventadas, para lo que GuitarSet no tiene: riffs en afinaciones graves de 6, 7 y 8 cuerdas,
palm mute, bends, ligados y pastillas que casi no dejan pasar la fundamental.

Cada cuerda es un Karplus-Strong: una línea de retardo que se realimenta un poco más opaca en cada vuelta.
"""

import numpy as np
from numba import njit

SR = 44100
AFINACIONES = [
    (40, 45, 50, 55, 59, 64),
    (38, 45, 50, 55, 59, 64),
    (35, 40, 45, 50, 55, 59, 64),
    (33, 40, 45, 50, 55, 59, 64),
    (30, 35, 40, 45, 50, 55, 59, 64),
    (28, 35, 40, 45, 50, 55, 59, 64),
]
ESCALAS = [(0, 3, 5, 7, 10), (0, 2, 3, 5, 7, 8, 10), (0, 2, 4, 5, 7, 9, 11), (0, 2, 3, 5, 7, 9, 10), (0, 2, 3, 5, 7, 8, 11)]


@njit(cache=True)
def vibrar(periodo, entrada, ganancia, opacidad):
    """`periodo`: muestras por vuelta, instante a instante. `ganancia`: cuánto queda en cada vuelta."""
    y = np.zeros(len(entrada))
    for i in range(len(entrada)):
        # el filtro que opaca atrasa `opacidad` muestras: se descuentan del retardo
        atras = i - (periodo[i] - opacidad[i])
        j = int(np.floor(atras))
        if j < 1:
            y[i] = entrada[i]
            continue
        r = atras - j
        ahora = (1 - r) * y[j] + r * y[j + 1]
        antes = (1 - r) * y[j - 1] + r * y[j]
        y[i] = entrada[i] + ganancia[i] * ((1 - opacidad[i]) * ahora + opacidad[i] * antes)
    return y


class Guitarra:
    """Un timbre elegido al azar. Se le escriben notas y al final suena."""

    def __init__(self, azar, largo):
        self.azar = azar
        base = AFINACIONES[azar.choice(len(AFINACIONES), p=(0.35, 0.15, 0.2, 0.1, 0.15, 0.05))]
        baja = 0 if len(base) == 8 else int(azar.choice([0, 0, 0, 1, 2, 3, 4, 5]))
        self.cuerdas = [c - baja for c in base]
        self.largo = largo
        self.pua = azar.uniform(0.04, 0.35)
        self.pastilla = azar.uniform(0.04, 0.3)
        self.opacidad = azar.uniform(0.08, 0.45)
        self.dura = azar.uniform(1.5, 7)
        self.cents = azar.uniform(-5, 5, 8)
        self.pulsadas = [[] for _ in range(8)]

    def tocar(self, cuerda, t, dur, pasos, fuerza=1.0, apagada=False, anotada=True):
        """`pasos`: [(segundos desde t, traste, cómo)], con `cómo` entre pua, ligada, slide, bend y vibrato. El
        primero es la púa. En bend el traste es a dónde llega, sin pisarlo."""
        self.pulsadas[cuerda].append((t, dur, pasos, fuerza, apagada, anotada))

    def sonar(self):
        """El audio y sus notas: (inicio, fin, altura, si parte)."""
        n = int(self.largo * SR)
        total, notas = np.zeros(n), []
        for cuerda, pulsadas in enumerate(self.pulsadas):
            pulsadas = sorted(pulsadas, key=lambda p: p[0])
            # en una cuerda, cada pulsada corta a la anterior
            siguientes = [p[0] for p in pulsadas[1:]] + [self.largo]
            pulsadas = [(t, min(dur, sig - t), *resto) for (t, dur, *resto), sig in zip(pulsadas, siguientes)]
            pulsadas = [p for p in pulsadas if p[1] > 0.02]
            if pulsadas:
                total += self._cuerda(cuerda, pulsadas, n)
                notas += [nota for p in pulsadas if p[-1] for nota in self._anotar(cuerda, *p[:3])]
        return total, np.array(sorted(notas), float).reshape(-1, 4)

    def _anotar(self, cuerda, t, dur, pasos):
        pisadas = [p for p in pasos if p[2] != "vibrato" and p[0] < dur - 0.02]
        for (desde, traste, como), siguiente in zip(pisadas, [*pisadas[1:], (dur,)]):
            # un bend cambia la altura que suena, pero no parte una nota
            yield t + desde, t + siguiente[0], self.cuerdas[cuerda] + traste, como != "bend"

    def _cuerda(self, cuerda, pulsadas, n):
        altura = np.full(n, float(self.cuerdas[cuerda]))
        entrada = np.zeros(n)
        dura = np.full(n, 0.05)
        opacidad = np.full(n, self.opacidad)
        for t, dur, pasos, fuerza, apagada, _ in pulsadas:
            a, b = int(t * SR), min(n, int((t + dur) * SR))
            if b - a < 200:
                continue
            curva = self._curva(self.cuerdas[cuerda], pasos, b - a)
            altura[a:b] = curva
            altura[b:] = curva[-1]
            dura[a:b] = self.azar.uniform(0.12, 0.4) if apagada else self.dura
            opacidad[a:b] = min(0.5, self.opacidad + (0.2 if apagada else 0))
            entrada[a:b] += self._pulsada(curva[0], b - a, fuerza)
            for desde, _, como in pasos[1:]:
                if como == "ligada":  # el dedo también golpea la cuerda, pero mucho menos
                    q = a + int(desde * SR)
                    if q < n:
                        golpe = self._pulsada(altura[q], n - q, 0.12 * fuerza)
                        entrada[q:] += golpe
        periodo = SR / (440 * 2 ** ((altura + self.cents[cuerda] / 100 - 69) / 12))
        # una cuerda aguda da más vueltas por segundo, así que en cada una pierde menos
        ganancia = 10 ** (-3 * periodo / SR / (dura * np.clip(2 ** ((52 - altura) / 24), 0.4, 1.6)))
        y = vibrar(periodo, entrada, ganancia, opacidad)
        i = np.arange(n)
        return y - np.interp(i - self.pastilla * periodo, i, y)

    def _curva(self, al_aire, pasos, n):
        t = np.arange(n) / SR
        curva = np.full(n, float(al_aire + pasos[0][1]))
        for desde, traste, como in pasos[1:]:
            q = int(desde * SR)
            if q >= n:
                break
            if como == "vibrato":
                hondo, hz = traste, self.azar.uniform(4.5, 7)
                curva[q:] += hondo * np.sin(2 * np.pi * hz * (t[q:] - t[q])) * np.clip((t[q:] - t[q]) / 0.15, 0, 1)
                continue
            demora = {"ligada": 0.004, "slide": self.azar.uniform(0.03, 0.09), "bend": self.azar.uniform(0.05, 0.3)}[como]
            avance = np.clip((t[q:] - t[q]) / demora, 0, 1)
            curva[q:] += (al_aire + traste - curva[q]) * (3 * avance**2 - 2 * avance**3)
        return curva

    def _pulsada(self, altura, n, fuerza):
        vuelta = SR / (440 * 2 ** ((altura - 69) / 12))
        largo = int(vuelta)
        ruido = self.azar.uniform(-1, 1, largo)
        suave = np.convolve(ruido, np.ones(3) / 3, "same") * 0.6 + np.linspace(1, -1, largo) * 0.7
        golpe = suave - np.roll(suave, int(self.pua * vuelta))
        y = np.zeros(n)
        y[: min(n, largo)] = fuerza * (golpe - golpe.mean())[:n]
        return y


def riff(g, azar):
    """Nota pedal, quintas, octavas y otros intervalos sobre las cuerdas graves, con y sin palm mute."""
    paso = 60 / azar.uniform(75, 200) / azar.choice([2, 3, 4])
    escala = ESCALAS[azar.integers(len(ESCALAS))]
    trastes = [f for f in range(13) if f % 12 in escala]
    pedal, apaga = azar.uniform(0.2, 0.7), azar.uniform(0, 0.95)
    quinta = g.cuerdas[1] - g.cuerdas[0]
    t = azar.uniform(0.05, 0.4)
    while t < g.largo - 0.3:
        dur = paso * azar.choice([1, 1, 1, 2, 2, 3, 4, 6])
        suena = dur * azar.uniform(0.5, 1)
        if azar.random() < 0.08:
            t += dur
            continue
        if azar.random() < pedal:
            veces = 1 if dur < 2 * paso else int(round(dur / paso))
            for k in range(veces):
                g.tocar(0, t + k * paso, paso * azar.uniform(0.6, 1), [(0, 0, "pua")], azar.uniform(0.6, 1), azar.random() < apaga)
        else:
            cuerda = int(azar.choice([0, 0, 0, 1, 1, 2]))
            traste = int(azar.choice(trastes))
            forma = [(0,), (0, 7), (0, 7), (0, 7, 12), (0, 7, 12), (0, 5), (0, 12), (0, 6), (0, 3), (0, 4)][azar.integers(10)]
            base = g.cuerdas[cuerda] + traste
            apagada = azar.random() < 0.3 * apaga
            for k, intervalo in enumerate(forma):
                otra = cuerda + (2 if intervalo == 12 and len(forma) == 2 and quinta != 7 else k)
                f = base + intervalo - g.cuerdas[otra]
                if 0 <= f <= 22:
                    g.tocar(otra, t + k * azar.uniform(0, 0.006), suena, [(0, f, "pua")], azar.uniform(0.7, 1), apagada)
        t += dur


def solo(g, azar):
    """Una melodía en una posición, con bends, vibratos, ligados y slides, y de a ratos dos o tres cuerdas."""
    paso = 60 / azar.uniform(70, 170) / azar.choice([2, 3, 4])
    escala, raiz, pos = ESCALAS[azar.integers(len(ESCALAS))], int(azar.integers(12)), int(azar.integers(1, 16))
    primera = len(g.cuerdas) - 6
    caja = [(s, f) for s in range(primera, len(g.cuerdas)) for f in range(pos - 1, pos + 5) if (g.cuerdas[s] + f - raiz) % 12 in escala]
    caja.sort(key=lambda q: g.cuerdas[q[0]] + q[1])
    k, dobles = len(caja) // 2, azar.choice([0.05, 0.2, 0.6])
    t = azar.uniform(0.05, 0.5)
    while t < g.largo - 0.3:
        dur = paso * azar.choice([1, 1, 1, 1, 2, 2, 3, 4, 8])
        k = int(np.clip(k + azar.choice([-3, -2, -1, -1, 1, 1, 2, 3]), 0, len(caja) - 1))
        s, f = caja[k]
        suena = dur * azar.uniform(0.75, 1.15)
        fuerza = azar.uniform(0.5, 1)
        if azar.random() < dobles:
            cuantas = 2 if azar.random() < 0.8 else 3
            salto = int(azar.choice([1, 1, 1, 2]))
            for j in range(cuantas):
                otra = s + j * salto
                cerca = [q for q in caja if q[0] == otra and abs(q[1] - f) <= 3]
                if j == 0 or cerca:
                    traste = f if j == 0 else cerca[azar.integers(len(cerca))][1]
                    g.tocar(otra, t + j * azar.uniform(0, 0.008), suena, [(0, traste, "pua")], fuerza)
        else:
            pasos, azarosa = [(0, f, "pua")], azar.random()
            if azarosa < 0.16 and suena > 0.18:
                sube = int(azar.choice([1, 2, 2, 2, 3]))
                desde = azar.uniform(0, 0.3) * suena
                pasos.append((desde, f + sube, "bend"))
                if azar.random() < 0.35 and suena > 0.4:
                    pasos.append((desde + azar.uniform(0.35, 0.6) * suena, f, "bend"))
            elif azarosa < 0.4 and suena > 0.12:
                vecinos = [q[1] for q in caja if q[0] == s and q[1] != f]
                desde = 0.0
                for _ in range(int(azar.integers(1, 4))):
                    desde += max(0.055, suena / 4)
                    if vecinos and desde < suena - 0.05:
                        actual = pasos[-1][1]
                        pasos.append((desde, int(azar.choice([v for v in [*vecinos, f] if v != actual])), "ligada"))
            elif azarosa < 0.48 and suena > 0.2:
                pasos.append((suena * azar.uniform(0.3, 0.6), max(0, f + int(azar.choice([-5, -3, -2, 2, 3, 5]))), "slide"))
            if suena > 0.35 and azar.random() < 0.5:
                pasos.append((max(p[0] for p in pasos) + 0.12, azar.uniform(0.1, 0.45), "vibrato"))
            g.tocar(s, t, suena, pasos, fuerza)
        t += dur * (1 if azar.random() < 0.92 else azar.uniform(1.5, 4))


def acordes(g, azar):
    """Acordes de 3 a 6 cuerdas en una posición cualquiera, rasgueados o arpegiados."""
    paso = 60 / azar.uniform(60, 150) / azar.choice([1, 2])
    escala, raiz = ESCALAS[azar.integers(len(ESCALAS))], int(azar.integers(12))
    arpegia = azar.random() < 0.4
    t = azar.uniform(0.05, 0.5)
    while t < g.largo - 0.5:
        pos = int(azar.choice([0, 0, 2, 3, 5, 7, 9, 12]))
        cuantas = int(azar.integers(3, 7))
        desde = int(azar.integers(0, len(g.cuerdas) - cuantas + 1))
        acorde = []
        for s in range(desde, desde + cuantas):
            posibles = [f for f in range(pos, pos + 4) if (g.cuerdas[s] + f - raiz) % 12 in escala]
            if posibles:
                acorde.append((s, int(azar.choice(posibles))))
        veces = int(azar.integers(1, 6))
        dur = paso * azar.choice([1, 1, 2])
        for k in range(veces):
            rasgueo = azar.uniform(0.001, 0.018)
            orden = acorde if azar.random() < 0.7 else acorde[::-1]
            if arpegia:
                orden = [acorde[i] for i in azar.permutation(len(acorde))]
            corta = azar.random() < 0.2
            for j, (s, f) in enumerate(orden):
                espera = j * (dur / len(acorde) if arpegia else rasgueo)
                hasta = (dur * veces - k * dur if arpegia else dur * (0.4 if corta else 1)) - espera
                if t + k * dur + espera < g.largo - 0.1 and hasta > 0.05:
                    g.tocar(s, t + k * dur + espera, hasta, [(0, f, "pua")], azar.uniform(0.5, 1))
        t += dur * veces


def ensuciar_la_mano(g, azar):
    """Cuerdas al aire que suenan apenas al mover la mano: están en el audio, pero nadie las tocó."""
    for _ in range(int(azar.integers(2, 12))):
        s = int(azar.integers(0, len(g.cuerdas)))
        t = azar.uniform(0, g.largo - 0.5)
        if not any(a < t + 0.3 and t < a + b for a, b, *_ in g.pulsadas[s]):
            g.tocar(s, t, azar.uniform(0.05, 0.5), [(0, 0, "pua")], azar.uniform(0.01, 0.06), azar.random() < 0.5, anotada=False)


def bajo(azar, largo):
    """El de la banda, para colarlo despacio: tampoco es de la guitarra."""
    g = Guitarra(azar, largo)
    g.cuerdas = [28, 33, 38, 43]
    paso = 60 / azar.uniform(70, 180) / azar.choice([1, 2])
    traste = 0
    for k in range(int(largo / paso)):
        if k % 4 == 0:
            traste = int(azar.integers(0, 10))
        g.tocar(int(azar.choice([0, 0, 1])), k * paso, paso * 0.95, [(0, traste, "pua")])
    return g.sonar()[0]


def pieza(azar, largo=24.0):
    g = Guitarra(azar, largo)
    [riff, solo, acordes][azar.choice(3, p=(0.4, 0.4, 0.2))](g, azar)
    if azar.random() < 0.4:
        ensuciar_la_mano(g, azar)
    return g.sonar()
