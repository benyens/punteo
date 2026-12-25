//! Qué acordes suenan, en qué escala está la canción, y qué papel cumple cada nota sobre cada acorde.

use serde::{Deserialize, Serialize};

use crate::modelos::{Activaciones, CUADROS_POR_SEGUNDO, NOTAS, PRIMERA_NOTA};
use crate::nota::nombre;
use crate::ritmo::Pulso;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Clase {
    Mayor,
    Mayor7,
    Dominante,
    Menor,
    Menor7,
    Semidisminuido,
    /// Raíz y quinta, sin tercera: el acorde de casi todo riff con distorsión.
    Quinta,
}

impl Clase {
    pub const TODAS: [Self; 7] =
        [Self::Mayor, Self::Menor, Self::Quinta, Self::Dominante, Self::Menor7, Self::Mayor7, Self::Semidisminuido];

    pub(crate) fn intervalos(self) -> &'static [i32] {
        match self {
            Self::Mayor => &[0, 4, 7],
            Self::Mayor7 => &[0, 4, 7, 11],
            Self::Dominante => &[0, 4, 7, 10],
            Self::Menor => &[0, 3, 7],
            Self::Menor7 => &[0, 3, 7, 10],
            Self::Semidisminuido => &[0, 3, 6, 10],
            Self::Quinta => &[0, 7],
        }
    }

    pub fn sufijo(self) -> &'static str {
        match self {
            Self::Mayor => "",
            Self::Mayor7 => "maj7",
            Self::Dominante => "7",
            Self::Menor => "m",
            Self::Menor7 => "m7",
            Self::Semidisminuido => "m7b5",
            Self::Quinta => "5",
        }
    }

    fn tercera(self) -> Option<i32> {
        self.intervalos().iter().copied().find(|i| (3..=4).contains(i))
    }
}

/// Un acorde y lo que dura, en segundos de la canción.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Acorde {
    pub desde: f64,
    pub hasta: f64,
    /// De 0 (Do) a 11 (Si).
    pub raiz: i32,
    pub clase: Clase,
}

impl Acorde {
    pub fn nombre(&self, escala: &Escala) -> String {
        format!("{}{}", escala.nombre(self.raiz), self.clase.sufijo())
    }

    fn tiene(&self, nota: i32) -> bool {
        self.clase.intervalos().contains(&(nota - self.raiz).rem_euclid(12))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Modo {
    Mayor,
    Mixolidio,
    Lidio,
    Menor,
    Dorico,
    Frigio,
    Blues,
    PentatonicaMenor,
    PentatonicaMayor,
    MenorArmonica,
    MenorMelodica,
    Locrio,
    FrigioDominante,
}

impl Modo {
    #[cfg(test)]
    pub const TODOS: [Self; 13] = [
        Self::Mayor,
        Self::Mixolidio,
        Self::Lidio,
        Self::Menor,
        Self::Dorico,
        Self::Frigio,
        Self::Blues,
        Self::PentatonicaMenor,
        Self::PentatonicaMayor,
        Self::MenorArmonica,
        Self::MenorMelodica,
        Self::Locrio,
        Self::FrigioDominante,
    ];

    pub(crate) fn intervalos(self) -> &'static [i32] {
        match self {
            Self::Mayor => &[0, 2, 4, 5, 7, 9, 11],
            Self::Mixolidio => &[0, 2, 4, 5, 7, 9, 10],
            Self::Lidio => &[0, 2, 4, 6, 7, 9, 11],
            Self::Menor => &[0, 2, 3, 5, 7, 8, 10],
            Self::Dorico => &[0, 2, 3, 5, 7, 9, 10],
            Self::Frigio => &[0, 1, 3, 5, 7, 8, 10],
            Self::Blues => &[0, 3, 5, 6, 7, 10],
            Self::PentatonicaMenor => &[0, 3, 5, 7, 10],
            Self::PentatonicaMayor => &[0, 2, 4, 7, 9],
            Self::MenorArmonica => &[0, 2, 3, 5, 7, 8, 11],
            Self::MenorMelodica => &[0, 2, 3, 5, 7, 9, 11],
            Self::Locrio => &[0, 1, 3, 5, 6, 8, 10],
            Self::FrigioDominante => &[0, 1, 4, 5, 7, 8, 10],
        }
    }

    fn pentatonica(self) -> &'static [i32] {
        match self {
            Self::Mayor | Self::Mixolidio | Self::Lidio | Self::PentatonicaMayor => &[0, 2, 4, 7, 9],
            Self::Menor | Self::Dorico | Self::Frigio | Self::Blues | Self::PentatonicaMenor => &[0, 3, 5, 7, 10],
            // sin la 7 menor, o sin la 5 justa, la de siempre se saldría de la escala
            Self::MenorArmonica | Self::MenorMelodica => &[0, 3, 5, 7, 11],
            Self::Locrio => &[0, 3, 5, 6, 10],
            Self::FrigioDominante => &[0, 4, 5, 7, 10],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Escala {
    /// De 0 (Do) a 11 (Si).
    pub tonica: i32,
    pub modo: Modo,
}

impl Escala {
    fn tiene(&self, nota: i32) -> bool {
        self.modo.intervalos().contains(&(nota - self.tonica).rem_euclid(12))
    }

    pub fn es_pentatonica(&self, nota: i32) -> bool {
        self.modo.pentatonica().contains(&(nota - self.tonica).rem_euclid(12))
    }

    /// Con sostenidos o bemoles según la armadura: en Mi mayor hay G#, en Fa menor hay Ab.
    pub(crate) fn nombre(&self, nota: i32) -> &'static str {
        let hasta_su_mayor = match self.modo {
            Modo::Mayor | Modo::Blues | Modo::PentatonicaMayor => 0,
            Modo::Mixolidio => 5,
            Modo::Lidio => 7,
            Modo::Menor | Modo::PentatonicaMenor | Modo::MenorArmonica | Modo::MenorMelodica => 3,
            Modo::Dorico => 10,
            Modo::Frigio | Modo::FrigioDominante => 8,
            Modo::Locrio => 1,
        };
        let nota = nota.rem_euclid(12);
        match (self.tonica + hasta_su_mayor).rem_euclid(12) {
            0 => nombre(nota),
            2 | 4 | 7 | 9 | 11 => SOSTENIDOS[nota as usize],
            6 if self.tonica != 3 => SOSTENIDOS[nota as usize],
            _ => BEMOLES[nota as usize],
        }
    }
}

const SOSTENIDOS: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
const BEMOLES: [&str; 12] = ["C", "Db", "D", "Eb", "E", "F", "Gb", "G", "Ab", "A", "Bb", "B"];

/// Cómo se llama cada nota, de Do a Si, mientras suena el acorde. Las del acorde se cuentan desde su raíz: la
/// tercera de Mi es G# aunque la canción esté en La menor.
pub fn nombres(escala: &Escala, acorde: &Acorde) -> [&'static str; 12] {
    const LETRAS: [&str; 7] = ["C", "D", "E", "F", "G", "A", "B"];
    let raiz = LETRAS.iter().position(|l| escala.nombre(acorde.raiz).starts_with(l)).unwrap_or(0);
    std::array::from_fn(|nota| {
        let lejos = match (nota as i32 - acorde.raiz).rem_euclid(12) {
            3 | 4 => 2,
            6 | 7 => 4,
            10 | 11 => 6,
            _ => 0,
        };
        let letra = LETRAS[(raiz + lejos) % 7];
        [SOSTENIDOS[nota], BEMOLES[nota]]
            .into_iter()
            .find(|n| lejos > 0 && acorde.tiene(nota as i32) && n.starts_with(letra))
            .unwrap_or(escala.nombre(nota as i32))
    })
}

/// Cuánto descansa el oído en una nota mientras suena un acorde.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Papel {
    Raiz,
    Acorde,
    /// Casi nunca choca.
    Pentatonica,
    /// Está en la escala, pero pide moverse.
    DePaso,
}

/// El papel de cada nota, de Do a Si, mientras suena el acorde. `None`: mejor no pasar por ahí.
///
/// Cuando el acorde trae una nota que no es de la escala, esa entra y sale la que ocupaba su lugar: un Mi mayor
/// en La menor cambia el Sol por Sol sostenido. En el blues no sale nada, porque ese choque es su gracia.
pub fn papeles(escala: &Escala, acorde: &Acorde) -> [Option<Papel>; 12] {
    std::array::from_fn(|nota| {
        let nota = nota as i32;
        // la otra tercera, la otra quinta o la otra séptima
        let rival = match (nota - acorde.raiz).rem_euclid(12) {
            3 | 6 | 10 => Some(nota + 1),
            4 | 7 | 11 => Some(nota - 1),
            _ => None,
        };
        let le_quitaron_el_lugar =
            escala.modo != Modo::Blues && rival.is_some_and(|r| acorde.tiene(r) && !escala.tiene(r));
        if (nota - acorde.raiz).rem_euclid(12) == 0 {
            Some(Papel::Raiz)
        } else if acorde.tiene(nota) {
            Some(Papel::Acorde)
        } else if !escala.tiene(nota) || le_quitaron_el_lugar {
            None
        } else if escala.es_pentatonica(nota) {
            Some(Papel::Pentatonica)
        } else {
            Some(Papel::DePaso)
        }
    })
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Armonia {
    /// Uno tras otro, de principio a fin de la canción.
    pub acordes: Vec<Acorde>,
    pub escala: Escala,
}

/// Lo que la persona corrige de la armonía. Igual que con las notas, lo que se oyó no se toca.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "tipo", rename_all = "lowercase")]
pub enum Arreglo {
    /// Cambia el acorde que suena en `t`, y si `en_toda` también los demás que se oyeron igual.
    Acorde {
        t: f64,
        raiz: i32,
        clase: Clase,
        en_toda: bool,
    },
    Escala {
        escala: Escala,
    },
}

impl Armonia {
    pub fn con(&self, arreglos: &[Arreglo]) -> Self {
        let mut nueva = self.clone();
        for arreglo in arreglos {
            match *arreglo {
                Arreglo::Escala { escala } => nueva.escala = escala,
                Arreglo::Acorde { t, raiz, clase, en_toda } => {
                    let Some(antes) = nueva.acordes.iter().position(|a| t < a.hasta) else { continue };
                    let igual = (nueva.acordes[antes].raiz, nueva.acordes[antes].clase);
                    for (i, acorde) in nueva.acordes.iter_mut().enumerate() {
                        if i == antes || (en_toda && (acorde.raiz, acorde.clase) == igual) {
                            (acorde.raiz, acorde.clase) = (raiz, clase);
                        }
                    }
                }
            }
        }
        nueva
    }

    pub fn en(&self, t: f64) -> &Acorde {
        let i = self.acordes.partition_point(|a| a.hasta <= t);
        &self.acordes[i.min(self.acordes.len() - 1)]
    }

    /// `activaciones`: las de todo lo que tiene altura en la canción, menos la voz.
    pub fn oir(activaciones: &Activaciones, pulso: &Pulso, dur: f64) -> Self {
        let beats: Vec<Beat> = pulso
            .beats
            .windows(2)
            .enumerate()
            .map(|(i, p)| Beat::oir(activaciones, p[0], p[1], pulso.lugar_en_el_compas(i)))
            .collect();
        let mut acordes: Vec<Acorde> = Vec::new();
        for (beat, (raiz, clase)) in beats.iter().zip(camino(&beats)) {
            match acordes.last_mut() {
                Some(a) if (a.raiz, a.clase) == (raiz, clase) => a.hasta = beat.hasta,
                _ => acordes.push(Acorde { desde: beat.desde, hasta: beat.hasta, raiz, clase }),
            }
        }
        if acordes.is_empty() {
            acordes.push(Acorde { desde: 0.0, hasta: dur, raiz: 0, clase: Clase::Quinta });
        }
        let ultimo = acordes.len() - 1;
        acordes[0].desde = 0.0;
        acordes[ultimo].hasta = acordes[ultimo].hasta.max(dur);
        Self { escala: escala(&beats, &acordes), acordes }
    }
}

/// Cuánto suena cada nota, de Do a Si, durante un beat.
struct Beat {
    desde: f64,
    hasta: f64,
    /// Todas las octavas juntas.
    todo: [f64; 12],
    /// Solo lo grave, donde vive la raíz.
    bajo: [f64; 12],
    /// Qué tan natural es cambiar de acorde aquí: 1 al partir el compás, 0,5 en la mitad, 0 si no.
    cambia: f64,
}

impl Beat {
    fn oir(activaciones: &Activaciones, desde: f64, hasta: f64, (lugar, compas): (usize, usize)) -> Self {
        let total = activaciones.nota.len();
        let a = ((desde * CUADROS_POR_SEGUNDO) as usize).min(total);
        let b = ((hasta * CUADROS_POR_SEGUNDO) as usize).clamp(a, total);
        let (mut todo, mut bajo) = ([0.0; 12], [0.0; 12]);
        for tecla in 0..NOTAS {
            let midi = tecla as i32 + PRIMERA_NOTA;
            let suena: f64 = activaciones.nota[a..b].iter().map(|c| c[tecla] as f64).filter(|v| *v > 0.12).sum::<f64>()
                / (b - a).max(1) as f64;
            let n = midi.rem_euclid(12) as usize;
            todo[n] += suena * if midi < 76 { 1.0 } else { 0.5 };
            bajo[n] += suena * ((60 - midi) as f64 / 20.0).clamp(0.0, 1.0);
        }
        for parte in [&mut todo, &mut bajo] {
            let tope = parte.iter().copied().fold(0.25, f64::max);
            parte.iter_mut().for_each(|v| *v /= tope);
        }
        let cambia = if lugar == 0 {
            1.0
        } else if compas % 2 == 0 && lugar == compas / 2 {
            0.5
        } else {
            0.0
        };
        Self { desde, hasta, todo, bajo, cambia }
    }

    /// Los pesos salen de ajustar sobre 180 acompañamientos reales (GuitarSet). En guitarristas y canciones
    /// que el ajuste no vio, acierta raíz y tercera en unos tres de cada cuatro beats.
    fn puntaje(&self, raiz: i32, clase: Clase) -> f64 {
        let nota = |parte: &[f64; 12], k: i32| parte[(raiz + k).rem_euclid(12) as usize];
        let de_la_clase = match clase {
            Clase::Mayor | Clase::Menor => 0.0,
            Clase::Mayor7 | Clase::Dominante | Clase::Menor7 => -0.75,
            Clase::Semidisminuido => -1.55,
            Clase::Quinta => -1.8,
        };
        let arriba: f64 = (0..12)
            .map(|k| {
                let peso = match k {
                    0 => 1.0,
                    k if !clase.intervalos().contains(&k) => -1.4,
                    3 | 4 | 10 | 11 => 1.9,
                    _ => 1.7,
                };
                peso * nota(&self.todo, k)
            })
            .sum();
        arriba + 3.4 * nota(&self.bajo, 0) + 0.6 * nota(&self.bajo, 7) + de_la_clase
    }
}

/// La secuencia de acordes más probable, sabiendo que cambian poco y casi siempre al partir un compás.
fn camino(beats: &[Beat]) -> Vec<(i32, Clase)> {
    let estados: Vec<(i32, Clase)> = (0..12).flat_map(|r| Clase::TODAS.map(|c| (r, c))).collect();
    let (mut acumulado, mut de_donde) = (vec![0f64; estados.len()], Vec::new());
    for beat in beats {
        let puntajes: Vec<f64> = estados.iter().map(|&(r, c)| beat.puntaje(r, c)).collect();
        let tope = puntajes.iter().copied().fold(f64::MIN, f64::max);
        let total = puntajes.iter().map(|p| (p - tope).exp()).sum::<f64>().ln() + tope;
        let mejor = (0..estados.len()).max_by(|&a, &b| acumulado[a].total_cmp(&acumulado[b])).unwrap_or(0);
        let desde_el_mejor = acumulado[mejor] - (5.5 - 3.2 * beat.cambia);
        let mut previos = Vec::with_capacity(estados.len());
        for (s, puntaje) in puntajes.iter().enumerate() {
            let sigue = acumulado[s] >= desde_el_mejor;
            previos.push(if sigue { s } else { mejor });
            acumulado[s] = if sigue { acumulado[s] } else { desde_el_mejor } + puntaje - total;
        }
        de_donde.push(previos);
    }
    let mut estado = (0..estados.len()).max_by(|&a, &b| acumulado[a].total_cmp(&acumulado[b])).unwrap_or(0);
    let mut camino: Vec<(i32, Clase)> = Vec::with_capacity(beats.len());
    for previos in de_donde.iter().rev() {
        camino.push(estados[estado]);
        estado = previos[estado];
    }
    camino.reverse();
    camino
}

fn escala(beats: &[Beat], acordes: &[Acorde]) -> Escala {
    let total: f64 = acordes.iter().map(|a| a.hasta - a.desde).sum::<f64>().max(1e-6);
    let mut suena = [0.0; 12];
    for beat in beats {
        for (s, v) in suena.iter_mut().zip(beat.todo) {
            *s += v * (beat.hasta - beat.desde);
        }
    }
    let todo = suena.iter().sum::<f64>().max(1e-6);
    let suena = |n: i32| suena[n.rem_euclid(12) as usize] / todo;
    let parte = |raiz: i32, cual: &dyn Fn(Clase) -> bool| -> f64 {
        let duran = acordes.iter().filter(|a| a.raiz == raiz.rem_euclid(12) && cual(a.clase));
        duran.map(|a| a.hasta - a.desde).sum::<f64>() / total
    };
    let puntaje = |tonica: i32, modo: Modo| {
        let (propia, ajena) = if modo == Modo::Menor { (3, 4) } else { (4, 3) };
        let con = |tercera: Option<i32>| parte(tonica, &|c| c.tercera() == tercera);
        // en menor, la sensible también es de la casa
        let sensible = if modo == Modo::Menor { 0.5 * suena(tonica + 11) } else { 0.0 };
        let orilla = [&acordes[0], &acordes[acordes.len() - 1]];
        let en_casa = |a: &&&Acorde| a.raiz == tonica && a.clase.tercera().is_none_or(|t| t == propia);
        2.0 * (modo.intervalos().iter().map(|k| suena(tonica + k)).sum::<f64>() + sensible)
            + con(Some(propia))
            + 0.6 * con(None)
            - 0.6 * con(Some(ajena))
            + 0.8 * parte(tonica + 7, &|_| true)
            + 0.6 * parte(tonica + 5, &|_| true)
            + 0.25 * orilla.iter().filter(en_casa).count() as f64
    };
    let (tonica, familia) = (0..12)
        .flat_map(|t| [(t, Modo::Mayor), (t, Modo::Menor)])
        .max_by(|a, b| puntaje(a.0, a.1).total_cmp(&puntaje(b.0, b.1)))
        .unwrap_or((0, Modo::Mayor));
    // el modo sale de la nota que lo distingue, si suena claramente más que su rival
    let gana = |una: i32, otra: i32| suena(tonica + una) > 1.5 * suena(tonica + otra) + 0.005;
    let septima = |raiz: i32| parte(raiz, &|c| c == Clase::Dominante);
    let modo = match familia {
        Modo::Menor if gana(1, 2) => Modo::Frigio,
        Modo::Menor if gana(9, 8) => Modo::Dorico,
        Modo::Menor => Modo::Menor,
        _ if septima(tonica) > 0.2 && septima(tonica + 5) > 0.05 => Modo::Blues,
        _ if gana(10, 11) => Modo::Mixolidio,
        _ if gana(6, 5) => Modo::Lidio,
        _ => Modo::Mayor,
    };
    Escala { tonica, modo }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    const LA_MENOR: Escala = Escala { tonica: 9, modo: Modo::Menor };

    fn acorde(desde: f64, raiz: i32, clase: Clase) -> Acorde {
        Acorde { desde, hasta: desde + 2.0, raiz, clase }
    }

    #[test]
    fn el_acorde_presta_sus_notas_a_la_escala() {
        let sobre_mi = papeles(&LA_MENOR, &acorde(0.0, 4, Clase::Mayor));
        assert_eq!(sobre_mi[8], Some(Papel::Acorde)); // Sol sostenido, que no es de la escala
        assert_eq!(sobre_mi[7], None); // y el Sol que chocaría con él se va
        assert_eq!(sobre_mi[4], Some(Papel::Raiz));
        assert_eq!(sobre_mi[2], Some(Papel::Pentatonica));
        assert_eq!(sobre_mi[9], Some(Papel::Pentatonica)); // la tónica se queda
        assert_eq!(sobre_mi[1], None);
    }

    #[test]
    fn el_blues_conserva_su_tercera_menor_sobre_el_acorde_mayor() {
        let blues_en_la = Escala { tonica: 9, modo: Modo::Blues };
        let sobre_la = papeles(&blues_en_la, &acorde(0.0, 9, Clase::Dominante));
        assert_eq!((sobre_la[0], sobre_la[1]), (Some(Papel::Pentatonica), Some(Papel::Acorde)));
    }

    #[test]
    fn corregir_un_acorde_no_toca_el_original() {
        let acordes = vec![acorde(0.0, 9, Clase::Menor), acorde(2.0, 5, Clase::Mayor), acorde(4.0, 9, Clase::Menor)];
        let oida = Armonia { acordes, escala: LA_MENOR };
        let cambio = |en_toda| Arreglo::Acorde { t: 0.5, raiz: 0, clase: Clase::Mayor7, en_toda };
        let nombres = |a: &Armonia| a.acordes.iter().map(|c| c.nombre(&a.escala)).collect::<Vec<_>>();
        assert_eq!(nombres(&oida.con(&[cambio(false)])), ["Cmaj7", "F", "Am"]);
        assert_eq!(nombres(&oida.con(&[cambio(true)])), ["Cmaj7", "F", "Cmaj7"]);
        assert_eq!(nombres(&oida), ["Am", "F", "Am"]);
        assert_eq!(oida.en(3.0), &oida.acordes[1]);
        assert_eq!(oida.en(99.0), &oida.acordes[2]);
    }

    #[test]
    fn las_notas_se_escriben_como_corresponde() {
        let mi_mayor = Escala { tonica: 4, modo: Modo::Mayor };
        assert_eq!(acorde(0.0, 8, Clase::Menor).nombre(&mi_mayor), "G#m");
        assert_eq!(acorde(0.0, 8, Clase::Mayor).nombre(&Escala { tonica: 5, modo: Modo::Menor }), "Ab");
        assert_eq!(nombres(&LA_MENOR, &acorde(0.0, 4, Clase::Mayor))[8], "G#");
        assert_eq!(nombres(&LA_MENOR, &acorde(0.0, 5, Clase::Menor))[8], "Ab");
        assert_eq!(nombres(&mi_mayor, &acorde(0.0, 9, Clase::Mayor7))[8], "G#");
    }
}
