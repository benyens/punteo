//! Ejercicios para aprender una escala o un arpegio en una posición del mástil.

use serde::{Deserialize, Serialize};

use crate::afinacion::Afinacion;
use crate::armonia::{Acorde, Clase, Escala, Modo};
use crate::mastil::Posicion;
use crate::nota::Nota;
use crate::ritmo::Pulso;
use crate::{Analisis, Instrumento, OIDO, Tramo};

/// A este tempo están escritos todos los ejercicios: la velocidad se cambia al reproducir.
const BPM: f64 = 100.0;
const COMPAS: usize = 4;

/// Lo que se está aprendiendo.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Material {
    Escala(Modo),
    Arpegio(Clase),
}

/// En qué orden se tocan las notas.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Dibujo {
    Subir,
    Terceras,
    Tres,
    Cuatro,
    /// Al azar, con tiempo para buscar cada una.
    Memoria,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Estudio {
    /// De 0 (Do) a 11 (Si).
    pub tonica: i32,
    pub material: Material,
    pub dibujo: Dibujo,
    /// Con la misma, [`Dibujo::Memoria`] pide siempre lo mismo.
    pub semilla: u64,
}

pub struct Leccion {
    pub analisis: Analisis,
    /// Los que suenan de fondo, uno por compás: los que más hacen notar el color de la escala.
    pub acordes: Vec<Acorde>,
}

/// Cómo se llama una nota de lo que se estudia, y qué lugar ocupa contando desde la raíz.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Grado {
    pub nombre: &'static str,
    pub grado: &'static str,
    /// Es del acorde que se arma sobre la raíz.
    pub del_acorde: bool,
}

impl Material {
    fn intervalos(self) -> &'static [i32] {
        match self {
            Self::Escala(modo) => modo.intervalos(),
            Self::Arpegio(clase) => clase.intervalos(),
        }
    }

    /// El arpegio se nombra y se reparte en el mástil como la escala de donde sale.
    fn modo(self) -> Modo {
        match self {
            Self::Escala(modo) => modo,
            Self::Arpegio(Clase::Mayor | Clase::Mayor7) => Modo::Mayor,
            Self::Arpegio(Clase::Dominante) => Modo::Mixolidio,
            Self::Arpegio(Clase::Menor | Clase::Menor7 | Clase::Quinta) => Modo::Menor,
            Self::Arpegio(Clase::Semidisminuido) => Modo::Locrio,
        }
    }

    /// Dos acordes que se turnan, contados desde la raíz. En cada modo, el segundo trae la nota que lo distingue.
    fn fondo(self) -> [(i32, Clase); 2] {
        let modo = match self {
            Self::Arpegio(clase) => return [(0, clase); 2],
            Self::Escala(modo) => modo,
        };
        match modo {
            Modo::Mayor => [(0, Clase::Mayor), (5, Clase::Mayor)],
            Modo::PentatonicaMayor => [(0, Clase::Mayor), (9, Clase::Menor)],
            Modo::Mixolidio => [(0, Clase::Mayor), (10, Clase::Mayor)],
            Modo::Lidio => [(0, Clase::Mayor), (2, Clase::Mayor)],
            Modo::Blues => [(0, Clase::Dominante), (5, Clase::Dominante)],
            Modo::Menor => [(0, Clase::Menor), (8, Clase::Mayor)],
            Modo::PentatonicaMenor => [(0, Clase::Menor), (10, Clase::Mayor)],
            Modo::Dorico => [(0, Clase::Menor7), (5, Clase::Dominante)],
            Modo::Frigio => [(0, Clase::Menor), (1, Clase::Mayor)],
            Modo::MenorArmonica => [(0, Clase::Menor), (7, Clase::Dominante)],
            Modo::MenorMelodica => [(0, Clase::Menor), (5, Clase::Dominante)],
            Modo::Locrio => [(0, Clase::Semidisminuido), (1, Clase::Mayor)],
            Modo::FrigioDominante => [(0, Clase::Mayor), (1, Clase::Mayor)],
        }
    }
}

impl Estudio {
    pub fn escala(&self) -> Escala {
        Escala { tonica: self.tonica, modo: self.material.modo() }
    }

    /// De Do a Si; `None` en las que no son de lo que se estudia.
    pub fn grados(&self) -> [Option<Grado>; 12] {
        let intervalos = self.material.intervalos();
        let acorde = self.material.fondo()[0].1.intervalos();
        std::array::from_fn(|nota| {
            let intervalo = (nota as i32 - self.tonica).rem_euclid(12);
            intervalos.contains(&intervalo).then(|| Grado {
                nombre: self.escala().nombre(nota as i32),
                grado: match intervalo {
                    0 => "1",
                    1 => "b2",
                    2 => "2",
                    3 => "b3",
                    4 => "3",
                    5 => "4",
                    6 if self.material == Material::Escala(Modo::Lidio) => "#4",
                    6 => "b5",
                    7 => "5",
                    8 => "b6",
                    9 => "6",
                    10 => "b7",
                    _ => "7",
                },
                del_acorde: acorde.contains(&intervalo),
            })
        })
    }

    pub fn leccion(&self, afinacion: &Afinacion, posicion: Posicion) -> Leccion {
        let lugares = self.lugares(&afinacion.cuerdas, posicion);
        let (orden, por_beat) = self.orden(&lugares);
        let en_beats = |i: usize| i as f64 / por_beat;
        // la última se queda sonando al menos un beat, y el ejercicio termina con su compás
        let compases = ((en_beats(orden.len() - 1) + 1.0) / COMPAS as f64).ceil() as usize;
        let beats = compases * COMPAS;
        let segundo = |beat: f64| beat * 60.0 / BPM;
        let mut notas = Vec::new();
        let mut cuerdas = Vec::new();
        for (i, &cual) in orden.iter().enumerate() {
            let hasta = if i + 1 == orden.len() { beats as f64 } else { en_beats(i + 1) };
            let (cuerda, midi) = lugares[cual];
            notas.push(Nota::nueva(segundo(en_beats(i)), segundo(hasta), midi));
            cuerdas.push(cuerda);
        }
        let fondo = self.material.fondo();
        let acordes = (0..compases).map(|i| {
            // al dar la vuelta siempre se vuelve a casa desde el otro acorde, o se queda en ella
            let (lejos, clase) = fondo[i % 2];
            let en = |compas: usize| segundo((compas * COMPAS) as f64);
            Acorde { desde: en(i), hasta: en(i + 1), raiz: (self.tonica + lejos) % 12, clase }
        });
        Leccion {
            acordes: acordes.collect(),
            analisis: Analisis {
                oido: OIDO,
                tramo: Tramo { desde: 0.0, hasta: segundo(beats as f64) },
                instrumento: Instrumento::Guitarra,
                notas,
                octavas: 0,
                cuerdas,
                afinacion: afinacion.clone(),
                pulso: Pulso {
                    beats: (0..=beats).map(|b| segundo(b as f64)).collect(),
                    unos: (0..beats).step_by(COMPAS).collect(),
                    bpm: BPM,
                },
                cents: 0.0,
            },
        }
    }

    /// Las notas de la posición, de grave a aguda: en qué cuerda va cada una y su altura.
    fn lugares(&self, cuerdas: &[i32], posicion: Posicion) -> Vec<(usize, i32)> {
        let grados = self.grados();
        let mut lugares: Vec<(usize, i32)> = Vec::new();
        for (cuerda, aire) in cuerdas.iter().enumerate() {
            for midi in aire + posicion.desde..=aire + posicion.hasta {
                // entre dos cuerdas a cuatro semitonos hay una nota que está en las dos
                let nueva = lugares.last().is_none_or(|(_, ultima)| *ultima < midi);
                if nueva && grados[midi.rem_euclid(12) as usize].is_some() {
                    lugares.push((cuerda, midi));
                }
            }
        }
        lugares
    }

    /// Qué notas de la posición tocar, una tras otra, y cuántas caben en un beat.
    fn orden(&self, lugares: &[(usize, i32)]) -> (Vec<usize>, f64) {
        let ultima = lugares.len() - 1;
        let raiz = lugares.iter().position(|(_, midi)| (midi - self.tonica).rem_euclid(12) == 0).unwrap_or(0);
        // sube desde la raíz más grave en grupos de `n`, un paso más arriba cada vez, y baja igual hasta lo más grave
        let en_grupos = |pasos: &[usize]| {
            let ancho = pasos[pasos.len() - 1];
            let sube = (raiz..=ultima.saturating_sub(ancho)).flat_map(|i| pasos.iter().map(move |p| i + p));
            let baja = (ancho..=ultima).rev().flat_map(|i| pasos.iter().map(move |p| i - p));
            sube.chain(baja).chain([raiz]).collect::<Vec<_>>()
        };
        match self.dibujo {
            // con tan pocas no hay de a cuántas agrupar
            _ if ultima < 4 && self.dibujo != Dibujo::Memoria => ((0..=ultima).chain((0..ultima).rev()).collect(), 2.0),
            Dibujo::Subir => {
                let mut orden: Vec<usize> = (raiz..=ultima).chain((0..ultima).rev()).collect();
                orden.extend(1..=raiz);
                (orden, 2.0)
            }
            Dibujo::Terceras => (en_grupos(&[0, 2]), 2.0),
            Dibujo::Tres => (en_grupos(&[0, 1, 2]), 3.0),
            Dibujo::Cuatro => (en_grupos(&[0, 1, 2, 3]), 4.0),
            Dibujo::Memoria => {
                let mut azar = self.semilla.wrapping_mul(0x9E37_79B9_7F4A_7C15);
                let mut orden: Vec<usize> = Vec::new();
                while orden.len() < 16 {
                    azar = azar.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                    let cual = (azar >> 33) as usize % lugares.len();
                    if orden.last() != Some(&cual) {
                        orden.push(cual);
                    }
                }
                (orden, 0.5)
            }
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::afinacion::{conocidas, por_clave};
    use crate::corregir;
    use crate::mastil::posiciones;

    fn todo_lo_que_se_estudia() -> Vec<Material> {
        Modo::TODOS.into_iter().map(Material::Escala).chain(Clase::TODAS.into_iter().map(Material::Arpegio)).collect()
    }

    #[test]
    fn la_pentatonica_de_la_se_toca_en_su_caja() {
        let material = Material::Escala(Modo::PentatonicaMenor);
        let estudio = Estudio { tonica: 9, material, dibujo: Dibujo::Subir, semilla: 0 };
        let afinacion = por_clave("estandar").unwrap();
        let leccion = estudio.leccion(&afinacion, Posicion { desde: 4, hasta: 8 });
        let tab = corregir(&leccion.analisis, &[]);
        let subida: Vec<_> = tab.notas[..12].iter().map(|n| (n.cuerda, n.traste)).collect();
        let caja = [(0, 5), (0, 8), (1, 5), (1, 7), (2, 5), (2, 7), (3, 5), (3, 7), (4, 5), (4, 8), (5, 5), (5, 8)];
        assert_eq!(subida, caja);
        assert_eq!(tab.notas.last().map(|n| n.oida.midi), Some(45), "termina en la raíz");
        let grados: Vec<_> = estudio.grados().into_iter().flatten().map(|g| (g.nombre, g.grado)).collect();
        assert_eq!(grados, [("C", "b3"), ("D", "4"), ("E", "5"), ("G", "b7"), ("A", "1")]);
    }

    #[test]
    fn todo_ejercicio_se_puede_tocar_sin_salir_de_la_posicion() {
        for (clave, _) in conocidas() {
            let afinacion = por_clave(clave).unwrap();
            for material in todo_lo_que_se_estudia() {
                for dibujo in [Dibujo::Subir, Dibujo::Terceras, Dibujo::Tres, Dibujo::Cuatro, Dibujo::Memoria] {
                    let estudio = Estudio { tonica: 4, material, dibujo, semilla: 3 };
                    for posicion in posiciones(&estudio.escala(), &afinacion.cuerdas) {
                        let Leccion { analisis, acordes } = estudio.leccion(&afinacion, posicion);
                        let tab = corregir(&analisis, &[]);
                        assert_eq!(tab.notas.len(), analisis.notas.len());
                        for n in &tab.notas {
                            assert!((posicion.desde..=posicion.hasta).contains(&n.traste), "{clave} {estudio:?} {n:?}");
                            assert!(estudio.grados()[n.oida.midi as usize % 12].is_some());
                        }
                        assert_eq!(acordes.last().map(|a| a.hasta), Some(analisis.tramo.hasta));
                    }
                }
            }
        }
    }

    #[test]
    fn el_fondo_de_una_escala_de_siete_notas_no_trae_otras() {
        for modo in Modo::TODOS.into_iter().filter(|m| m.intervalos().len() == 7) {
            for (lejos, clase) in Material::Escala(modo).fondo() {
                let ajena = clase.intervalos().iter().find(|i| !modo.intervalos().contains(&((*i + lejos) % 12)));
                assert_eq!(ajena, None, "{modo:?}, acorde a {lejos}");
            }
        }
    }
}
