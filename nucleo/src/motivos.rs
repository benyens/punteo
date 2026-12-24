//! Ideas rítmicas y melódicas sacadas de la propia canción: un compás de lo que canta la voz o toca la
//! guitarra, sin su tono, para volver a usarlo sobre otros acordes.

use serde::{Deserialize, Serialize};

use crate::nota::Nota;
use crate::ritmo::Pulso;
use crate::solo::{Curva, PASO};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Motivo {
    /// Segundo de la canción donde aparece.
    pub t: f64,
    /// Beats de su compás.
    pub beats: usize,
    pub golpes: Vec<Golpe>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Golpe {
    /// En beats desde que parte el compás.
    pub en: f64,
    pub dura: f64,
    /// Semitonos desde el golpe anterior.
    pub paso: i32,
}

/// Los compases de una melodía que dan para una idea: entre tres notas y tres por beat.
pub fn sacar(melodia: &[Nota], pulso: &Pulso) -> Vec<Motivo> {
    let compases = pulso.compases();
    compases
        .iter()
        .filter_map(|&(primero, beats)| {
            let en_beats = |t: f64| pulso.en_beats(t) - primero as f64;
            let del_compas = melodia.iter().filter(|n| (-0.12..beats as f64 - 0.12).contains(&en_beats(n.ini)));
            let mut golpes: Vec<(Golpe, i32)> = Vec::new();
            for nota in del_compas {
                let en = a_la_grilla(en_beats(nota.ini)).clamp(0.0, beats as f64 - 0.25);
                let dura = (en_beats(nota.fin) - en).min(beats as f64 - en).max(0.2);
                match golpes.last() {
                    Some((g, _)) if en - g.en < 0.2 => continue,
                    Some((_, midi)) => golpes.push((Golpe { en, dura, paso: nota.midi - midi }, nota.midi)),
                    None => golpes.push((Golpe { en, dura, paso: 0 }, nota.midi)),
                }
            }
            let sirve = golpes.len() >= 3 && golpes.len() <= 3 * beats;
            let golpes = golpes.into_iter().map(|(g, _)| g).collect();
            sirve.then(|| Motivo { t: pulso.beats[primero], beats, golpes })
        })
        .collect()
}

/// A la semicorchea o al tresillo más cercano.
fn a_la_grilla(beats: f64) -> f64 {
    let (recta, tresillo) = ((beats * 4.0).round() / 4.0, (beats * 3.0).round() / 3.0);
    // el tresillo tiene que calzar bastante mejor para creerle
    if (beats - tresillo).abs() < 0.4 * (beats - recta).abs() { tresillo } else { recta }
}

/// Las notas de una voz: tramos donde la altura se queda cerca de un semitono.
pub fn cantar(curva: &Curva, cents: f64) -> Vec<Nota> {
    const MINIMO: f64 = 0.09;
    let mut notas: Vec<Nota> = Vec::new();
    let mut actual: Option<(f64, f64, i32)> = None;
    let mut fuera = 0;
    let mut cerrar = |nota: Option<(f64, f64, i32)>| {
        notas.extend(nota.filter(|(a, b, _)| b - a >= MINIMO).map(|(a, b, midi)| Nota::nueva(a, b, midi)));
    };
    for (t, midi) in curva.t.iter().copied().zip(curva.midi.iter().map(|m| m - cents / 100.0)) {
        let se_queda = actual.is_some_and(|(_, _, m)| midi.is_finite() && (midi - m as f64).abs() < 0.7);
        if se_queda {
            fuera = 0;
            actual = actual.map(|(a, _, m)| (a, t + PASO, m));
            continue;
        }
        fuera += 1;
        // cuatro cuadros seguidos en otra parte: la nota terminó
        if actual.is_none() || fuera >= 4 {
            cerrar(actual.take());
            fuera = 0;
            actual = midi.is_finite().then(|| (t, t + PASO, midi.round() as i32));
        }
    }
    cerrar(actual);
    notas
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn pulso() -> Pulso {
        Pulso { beats: (0..=8).map(|i| i as f64 * 0.5).collect(), unos: vec![0, 4], bpm: 120.0 }
    }

    #[test]
    fn un_motivo_es_el_ritmo_y_el_dibujo_de_un_compas() {
        // tocado por una persona: cada nota un poco corrida
        let tocadas = [(0.02, 0.2, 64), (0.24, 0.48, 67), (0.51, 1.4, 65), (2.0, 3.9, 60)];
        let melodia: Vec<Nota> = tocadas.iter().map(|&(a, b, m)| Nota::nueva(a, b, m)).collect();
        let motivos = sacar(&melodia, &pulso());
        assert_eq!(motivos.len(), 1, "un compás con una sola nota no es una idea");
        let dibujo: Vec<(f64, i32)> = motivos[0].golpes.iter().map(|g| (g.en, g.paso)).collect();
        assert_eq!(dibujo, [(0.0, 0), (0.5, 3), (1.0, -2)]);
    }

    #[test]
    fn reconoce_los_tresillos() {
        assert_eq!([0.26, 0.35, 0.49, 0.66].map(a_la_grilla), [0.25, 1.0 / 3.0, 0.5, 2.0 / 3.0]);
    }

    #[test]
    fn la_voz_tiembla_pero_canta_notas() {
        let altura = |t: f64| match t {
            t if t < 0.8 => 60.0 + 0.4 * (35.0 * t).sin(),
            t if t < 1.0 => f64::NAN,
            t if t < 1.05 => 60.0 + 80.0 * (t - 1.0), // sube arrastrando hasta la que sigue
            _ => 64.0 + 0.3 * (30.0 * t).sin(),
        };
        let t: Vec<f64> = (0..).map(|i| i as f64 * PASO).take_while(|t| *t < 1.8).collect();
        let curva = Curva { midi: t.iter().map(|t| altura(*t)).collect(), t };
        let notas: Vec<i32> = cantar(&curva, 0.0).iter().map(|n| n.midi).collect();
        assert_eq!(notas, [60, 64]);
    }
}
