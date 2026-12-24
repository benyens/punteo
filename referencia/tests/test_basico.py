"""uv run --with pytest pytest"""
import numpy as np
import pytest
from sacasolos import afinacion, digitacion, exportar, ritmo, solo
from sacasolos.tipos import Nota

SR = 44100
E = afinacion.AFINACIONES["estandar"][1]


def cuerda(curva, amp=0.3):
    """Tono con armónicos que sigue una curva de altura MIDI, con golpe de púa al principio."""
    f = 440 * 2 ** ((curva - 69) / 12); fase = 2 * np.pi * np.cumsum(f) / SR; t = np.arange(len(curva)) / SR
    x = sum(np.sin(k * fase) / k * np.exp(-t * (1 + 0.6 * k)) for k in range(1, 9))
    n = min(300, len(x)); x[:n] += np.random.default_rng(0).standard_normal(n) * np.linspace(1, 0, n)
    return (amp * x).astype(np.float32)


def frase(*partes):
    return np.concatenate([np.zeros(SR // 4, np.float32), *partes, np.zeros(SR // 4, np.float32)])


def test_notas_sueltas():
    x = frase(*[cuerda(np.full(SR // 3, float(m))) for m in (64, 67, 69, 72)])
    notas, _, cents = solo.transcribir(x, SR)
    assert [n.midi for n in notas] == [64, 67, 69, 72] and abs(cents) < 5


def test_bend_de_un_tono_es_una_sola_nota():
    t = np.arange(SR) / SR
    notas, _, _ = solo.transcribir(frase(cuerda(69 + 2 * np.clip((t - 0.1) / 0.15, 0, 1))), SR, cents=0)
    assert len(notas) == 1 and notas[0].midi == 69 and notas[0].bend == 2


def test_grabacion_corrida():
    x = frase(*[cuerda(np.full(SR // 3, m - 0.35)) for m in (64, 67, 69, 72, 74)])
    notas, _, cents = solo.transcribir(x, SR)
    assert abs(cents + 35) < 6 and [n.midi for n in notas] == [64, 67, 69, 72, 74]


def test_digitacion_se_queda_en_la_caja():
    n = [Nota(i * 0.2, i * 0.2 + 0.19, m) for i, m in enumerate((57, 60, 62, 64, 67, 69, 72))]
    digitacion.digitar(n, E)
    assert max(x.traste for x in n) - min(x.traste for x in n) <= 4 and all(E[x.cuerda] + x.traste == x.midi for x in n)


@pytest.mark.parametrize("clave,grave", [("estandar", 40), ("eb", 39), ("drop-c", 36)])
def test_afinacion(clave, grave):
    n = []
    for i in range(40):
        t = i * 0.3
        if i % 2:
            n.append(Nota(t, t + 0.25, grave))
        else:
            r = grave + (3, 5, 7)[i % 3]; n += [Nota(t, t + 0.25, r), Nota(t, t + 0.25, r + 7), Nota(t, t + 0.25, r + 12)]
    assert afinacion.deducir(n, grave - 12).clave == clave


def test_afinacion_escrita():
    assert afinacion.por_clave("C G C F A D").cuerdas == (36, 43, 48, 53, 57, 62)


def test_exportar_llena_los_compases(tmp_path):
    guitarpro = pytest.importorskip("guitarpro")
    p = ritmo.Pulso(np.arange(0, 15) * 0.5, np.arange(0, 15, 7), "prueba", 120.0)
    n = [Nota(t, t + d, m) for t, d, m in ((0, .25, 64), (.25, .25, 67), (.5, .16, 69), (.67, .16, 67), (.83, .16, 64), (1.5, 1.4, 62), (4, .1, 60))]
    digitacion.digitar(n, E); b = ritmo.cuantizar(n, p); exportar.a_gp5(tmp_path / "a.gp5", b, p, E, n, "prueba")
    m = guitarpro.parse(str(tmp_path / "a.gp5")).tracks[0].measures
    assert m[0].timeSignature.numerator == 7 and all(sum(x.duration.time for x in c.voices[0].beats) == c.length for c in m)
    exportar.a_midi(tmp_path / "a.mid", n, p); assert "|" in exportar.a_texto(b, p, E, n)
