from __future__ import annotations
from dataclasses import dataclass, field

NOMBRES = ["C", "C#", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B"]


def nombre(midi: int, octava: bool = True) -> str:
    return NOMBRES[midi % 12] + (str(midi // 12 - 1) if octava else "")


@dataclass
class Nota:
    ini: float                      # segundos
    fin: float
    midi: int                       # altura donde pisa el dedo (sin contar el bend)
    fuerza: float = 1.0             # 0..1, confianza del modelo
    ligada: bool = False            # hammer-on / pull-off: sin ataque de púa
    slide: bool = False             # se llega deslizando desde la nota anterior
    vibrato: bool = False
    bend: float = 0.0               # semitonos máximos (0 = sin bend)
    curva: list = field(default_factory=list)   # [(seg desde ini, semitonos)] del bend
    cuerda: int = -1                # 0 = la más grave
    traste: int = -1

    @property
    def dur(self) -> float:
        return self.fin - self.ini
