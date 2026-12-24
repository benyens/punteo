//! Lo que la persona cambia sobre lo que oyó el motor.

use serde::{Deserialize, Serialize};

use crate::digitacion::{JUNTAS, Lugar, TRASTES, digitar};
use crate::{Afinacion, Analisis, Nota, NotaTab, Tab, afinacion, ritmo};

/// Una corrección de la persona. `nota` es el id de la nota: su índice en [`Analisis::notas`] o, si la puso la
/// persona, el que sigue al de la última.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "tipo", rename_all = "lowercase")]
pub enum Cambio {
    /// Una nota que faltaba.
    Poner {
        ini: f64,
        fin: f64,
        cuerda: usize,
        traste: i32,
    },
    /// La misma altura en otra cuerda.
    Mover {
        nota: usize,
        cuerda: usize,
    },
    /// Otro traste, así que otra altura. Queda sin bend: la persona dijo exactamente qué nota es.
    Pisar {
        nota: usize,
        cuerda: usize,
        traste: i32,
    },
    /// En otro momento, o de otro largo.
    Correr {
        nota: usize,
        ini: f64,
        fin: f64,
    },
    Borrar {
        nota: usize,
    },
    Afinar {
        clave: String,
    },
}

/// Aplica los cambios en orden sobre el análisis; deshacer es sacar el último y volver a llamar.
///
/// Al mover una nota de cuerda, la digitación del resto se acomoda a ella. Desde que la persona escribe una nota, en
/// cambio, nada se mueve solo: cada una queda donde estaba, y la que cae sobre otra la reemplaza.
pub fn corregir(analisis: &Analisis, cambios: &[Cambio]) -> Tab {
    let cuerda = |i| analisis.cuerdas.get(i).copied();
    let puestas = analisis.notas.iter().enumerate().map(|(i, nota)| Puesta { nota: nota.clone(), cuerda: cuerda(i) });
    let mut hoja = Hoja { puestas: puestas.map(Some).collect(), afinacion: analisis.afinacion.clone(), a_mano: false };
    cambios.iter().for_each(|cambio| hoja.cambiar(cambio));

    let (ids, puestas) = hoja.en_orden();
    let lugares = hoja.lugares(&puestas);
    let mut notas: Vec<NotaTab> = Vec::new();
    for ((id, Puesta { nota: mut oida, .. }), lugar) in ids.into_iter().zip(puestas).zip(lugares) {
        let Some(lugar) = lugar else { continue };
        // un ligado en otra cuerda no es ligado
        if notas.last().is_none_or(|previa: &NotaTab| previa.cuerda != lugar.cuerda) {
            oida.ligada = false;
            oida.slide = false;
        }
        notas.push(NotaTab { id, oida, cuerda: lugar.cuerda, traste: lugar.traste });
    }
    // en una cuerda suena una nota a la vez
    for i in 0..notas.len() {
        let siguiente = notas[i + 1..].iter().find(|n| n.cuerda == notas[i].cuerda && n.oida.ini > notas[i].oida.ini);
        if let Some(ini) = siguiente.map(|n| n.oida.ini) {
            notas[i].oida.fin = notas[i].oida.fin.min(ini);
        }
    }
    let solo_oidas: Vec<Nota> = notas.iter().map(|n| n.oida.clone()).collect();
    let beats = ritmo::cuantizar(&solo_oidas, &analisis.pulso);
    Tab { notas, afinacion: hoja.afinacion, pulso: analisis.pulso.clone(), beats }
}

#[derive(Clone)]
struct Puesta {
    nota: Nota,
    /// Donde la fijó la persona; si no, la elige la digitación.
    cuerda: Option<usize>,
}

/// La tab mientras se le aplican los cambios. El lugar de cada nota en `puestas` es su id, así que las que se van
/// dejan su hueco.
struct Hoja {
    puestas: Vec<Option<Puesta>>,
    afinacion: Afinacion,
    a_mano: bool,
}

impl Hoja {
    fn cambiar(&mut self, cambio: &Cambio) {
        match *cambio {
            Cambio::Poner { ini, fin, cuerda, traste } => {
                self.dejar_quietas();
                let midi = self.altura(cuerda, traste).filter(|_| ini >= 0.0 && fin > ini);
                // aunque no sirva ocupa su id, para que los que siguen no se corran
                self.puestas.push(midi.map(|midi| Puesta { nota: Nota::nueva(ini, fin, midi), cuerda: Some(cuerda) }));
                self.despejar(self.puestas.len() - 1);
            }
            Cambio::Mover { nota, cuerda } => {
                let Some(Some(puesta)) = self.puestas.get(nota) else { return };
                let cabe = |aire: &i32| (0..=TRASTES).contains(&(puesta.nota.midi - aire));
                if self.afinacion.cuerdas.get(cuerda).is_some_and(cabe) {
                    self.ajustar(nota, |puesta| puesta.cuerda = Some(cuerda));
                }
            }
            Cambio::Pisar { nota, cuerda, traste } => {
                let Some(midi) = self.altura(cuerda, traste) else { return };
                self.dejar_quietas();
                self.ajustar(nota, |puesta| {
                    puesta.cuerda = Some(cuerda);
                    puesta.nota.midi = midi;
                    puesta.nota.fuerza = 1.0;
                    puesta.nota.bend = 0.0;
                    puesta.nota.curva.clear();
                });
            }
            Cambio::Correr { nota, ini, fin } => {
                if ini >= 0.0 && fin > ini {
                    self.dejar_quietas();
                    self.ajustar(nota, |puesta| (puesta.nota.ini, puesta.nota.fin) = (ini, fin));
                }
            }
            Cambio::Borrar { nota } => {
                if let Some(puesta) = self.puestas.get_mut(nota) {
                    *puesta = None;
                }
            }
            Cambio::Afinar { ref clave } => {
                if let Some(nueva) = afinacion::por_clave(clave) {
                    self.afinacion = nueva;
                    // con otra afinación, una cuerda fijada antes ya no significa lo mismo
                    self.puestas.iter_mut().flatten().for_each(|p| p.cuerda = None);
                    self.a_mano = false;
                }
            }
        }
    }

    fn altura(&self, cuerda: usize, traste: i32) -> Option<i32> {
        let aire = self.afinacion.cuerdas.get(cuerda)?;
        (0..=TRASTES).contains(&traste).then_some(aire + traste)
    }

    fn ajustar(&mut self, nota: usize, ajuste: impl FnOnce(&mut Puesta)) {
        if let Some(Some(puesta)) = self.puestas.get_mut(nota) {
            ajuste(puesta);
            self.despejar(nota);
        }
    }

    /// Fija todas las notas donde las tenía la digitación.
    fn dejar_quietas(&mut self) {
        if self.a_mano {
            return;
        }
        let (ids, puestas) = self.en_orden();
        for ((id, puesta), lugar) in ids.into_iter().zip(&puestas).zip(self.lugares(&puestas)) {
            self.puestas[id] = lugar.map(|l| Puesta { cuerda: Some(l.cuerda), ..puesta.clone() });
        }
        self.a_mano = true;
    }

    /// Escribiendo a mano, saca la que ya estaba en esa cuerda y ese momento.
    fn despejar(&mut self, nota: usize) {
        let Some(Some(Puesta { nota: Nota { ini, .. }, cuerda })) = self.puestas.get(nota).cloned() else { return };
        for (id, otra) in self.puestas.iter_mut().enumerate() {
            let encima = |o: &mut Puesta| o.cuerda == cuerda && (o.nota.ini - ini).abs() < JUNTAS;
            if self.a_mano && id != nota {
                otra.take_if(encima);
            }
        }
    }

    fn en_orden(&self) -> (Vec<usize>, Vec<Puesta>) {
        let mut quedan: Vec<(usize, Puesta)> =
            self.puestas.iter().enumerate().filter_map(|(id, p)| Some((id, p.clone()?))).collect();
        quedan.sort_by(|(_, a), (_, b)| a.nota.ini.total_cmp(&b.nota.ini));
        quedan.into_iter().unzip()
    }

    fn lugares(&self, puestas: &[Puesta]) -> Vec<Option<Lugar>> {
        let cuerdas = &self.afinacion.cuerdas;
        if self.a_mano {
            let escrita = |p: &Puesta| p.cuerda.map(|cuerda| Lugar { cuerda, traste: p.nota.midi - cuerdas[cuerda] });
            return puestas.iter().map(escrita).collect();
        }
        let oidas: Vec<Nota> = puestas.iter().map(|p| p.nota.clone()).collect();
        let fijas: Vec<Option<usize>> = puestas.iter().map(|p| p.cuerda).collect();
        digitar(&oidas, &fijas, cuerdas)
    }
}
