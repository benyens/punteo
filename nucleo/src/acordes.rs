//! Acordes y notas dobles dentro de un solo.
//!
//! El motor de solos sigue una sola altura, y es el que manda. La red polifónica oye además el resto,
//! pero con distorsión inventa armónicos: cada nota que agrega pasa por un examen.

use crate::golpes::Golpes;
use crate::modelos::{Activaciones, CUADROS_POR_SEGUNDO, NOTAS, PRIMERA_NOTA};
use crate::nota::Nota;
use crate::polifonia;
use crate::senal::{interpolar, percentil};

const MAX_NOTAS: usize = 4;
/// Semitonos entre la más grave y la más aguda que una mano alcanza en un solo.
const MAX_ANCHO: i32 = 19;
/// Notas que parten con menos segundos de diferencia son del mismo ataque.
const JUNTAS: f64 = 0.05;

pub fn completar(notas: Vec<Nota>, activaciones: &Activaciones, golpes: &Golpes, mas_grave: i32) -> Vec<Nota> {
    let mut notas = separar_resultantes(notas, activaciones);
    let ya_esta =
        |oida: &Nota| notas.iter().any(|n| (n.ini - oida.ini).abs() < 0.07 && (n.midi - oida.midi).abs() <= 1);
    let candidatas: Vec<Nota> =
        polifonia::notas(activaciones, mas_grave, 0.4).into_iter().filter(|n| !ya_esta(n)).collect();
    let solas: Vec<f64> = candidatas.iter().map(|n| parecido(n, &notas, activaciones, golpes)).collect();
    // donde ya se oyen acordes, lo más probable es que venga otro
    let aprobadas: Vec<(f64, Nota)> = candidatas
        .iter()
        .zip(&solas)
        .map(|(n, p)| (0.93 * p + 3.99 * cuantos_acordes_cerca(n, &notas, &candidatas, &solas) - 1.51, n.clone()))
        .filter(|(p, _)| *p > 0.0)
        .collect();
    agregar(&mut notas, aprobadas);
    notas
}

/// Qué tanto se parece a una nota de verdad: positivo es que sí. Los pesos salen de una regresión
/// logística sobre interpretaciones reales (GOAT, GuitarSet) y sintéticas, validada dejando fuera cada
/// grabación por turno.
fn parecido(oida: &Nota, notas: &[Nota], activaciones: &Activaciones, golpes: &Golpes) -> f64 {
    let cuadro = (oida.ini * CUADROS_POR_SEGUNDO) as usize;
    let k = tecla(oida.midi);
    let ataque = maximo(&activaciones.ataque, cuadro.saturating_sub(1)..cuadro + 3, k..=k);
    let seguida = notas.iter().rfind(|n| n.ini - 0.03 <= oida.ini && oida.ini < n.fin);
    let (sostenida, se_mueve) = seguida.map_or((0.0, false), |n| {
        let k = tecla(altura_en(n, oida.ini).round() as i32);
        let presencia = maximo(&activaciones.nota, cuadro..cuadro + 8, k.saturating_sub(1)..=(k + 1).min(NOTAS - 1));
        (presencia, n.bend > 0.0 || n.vibrato)
    });
    8.25 * ataque + 0.37 * golpes.energia(cuadro).clamp(-4.0, 0.5)
        - 1.82 * sostenida
        - if se_mueve { 1.13 } else { 0.0 }
        - 4.92
}

fn altura_en(nota: &Nota, t: f64) -> f64 {
    if nota.curva.is_empty() {
        return nota.midi as f64;
    }
    let (ts, semitonos): (Vec<f64>, Vec<f64>) = nota.curva.iter().copied().unzip();
    nota.midi as f64 + interpolar(t - nota.ini, &ts, &semitonos)
}

/// De los ataques a menos de tres segundos, qué parte trae una nota agregada.
fn cuantos_acordes_cerca(oida: &Nota, notas: &[Nota], candidatas: &[Nota], solas: &[f64]) -> f64 {
    let ranura = |n: &Nota| (n.ini / JUNTAS).round() as i64;
    let cerca = |r: &i64| (*r as f64 * JUNTAS - oida.ini).abs() < 3.0;
    let propia = candidatas.iter().zip(solas).any(|(n, p)| *p > 0.0 && std::ptr::eq(n, oida)) as usize;
    let mut con_acorde: Vec<i64> =
        candidatas.iter().zip(solas).filter(|(_, p)| **p > 0.0).map(|(n, _)| ranura(n)).filter(cerca).collect();
    let mut todos: Vec<i64> = notas.iter().map(ranura).filter(cerca).chain(con_acorde.iter().copied()).collect();
    for ranuras in [&mut con_acorde, &mut todos] {
        ranuras.sort_unstable();
        ranuras.dedup();
    }
    (con_acorde.len() - propia) as f64 / todos.len().saturating_sub(1).max(3) as f64
}

/// Suma las aprobadas, de la más segura a la menos, mientras el ataque se pueda tocar con una mano.
fn agregar(notas: &mut Vec<Nota>, mut aprobadas: Vec<(f64, Nota)>) {
    aprobadas.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (_, mut nota) in aprobadas {
        let del_ataque: Vec<&Nota> = notas.iter().filter(|n| (n.ini - nota.ini).abs() < JUNTAS).collect();
        let alturas = || del_ataque.iter().map(|n| n.midi).chain([nota.midi]);
        let ancho = alturas().max().unwrap_or(0) - alturas().min().unwrap_or(0);
        if del_ataque.len() >= MAX_NOTAS || ancho > MAX_ANCHO || del_ataque.iter().any(|n| n.midi == nota.midi) {
            continue;
        }
        if let Some(primera) = del_ataque.first() {
            nota.ini = primera.ini;
        }
        notas.push(nota);
    }
    notas.sort_by(|a, b| a.ini.total_cmp(&b.ini).then(a.midi.cmp(&b.midi)));
}

/// Dos notas con distorsión producen una tercera, más grave: la fundamental que tendrían en común. El
/// detector sigue esa. Se reconoce porque cae muy por debajo de lo que se viene tocando y las dos
/// verdaderas se asoman encima, a una distancia que depende solo del intervalo.
fn separar_resultantes(notas: Vec<Nota>, activaciones: &Activaciones) -> Vec<Nota> {
    /// Semitonos desde la resultante hasta cada nota: cuarta y tercera mayor. La quinta queda fuera a
    /// propósito: su resultante se ve igual que una nota grave con su octava.
    const INTERVALOS: [(usize, usize); 2] = [(19, 24), (24, 28)];
    const CAIDA: f64 = 9.0;
    let alturas: Vec<(f64, f64)> = notas.iter().map(|n| (n.ini, n.midi as f64)).collect();
    notas
        .into_iter()
        .flat_map(|nota| {
            let cerca: Vec<f64> = alturas.iter().filter(|(t, _)| (t - nota.ini).abs() < 3.0).map(|(_, m)| *m).collect();
            if nota.bend > 0.0 || percentil(&cerca, 60.0) - (nota.midi as f64) < CAIDA {
                return vec![nota];
            }
            let base = tecla(nota.midi);
            let cuadros = ((nota.dur() * CUADROS_POR_SEGUNDO) as usize).clamp(6, 10) - 2;
            let suena = presencia(activaciones, nota.ini + 2.0 / CUADROS_POR_SEGUNDO, cuadros);
            let mejor = INTERVALOS
                .iter()
                .filter(|(_, b)| base + b < NOTAS)
                .map(|&(a, b)| (suena[base + a].min(suena[base + b]), a, b))
                // en una nota grave de verdad, la octava sonaría tan fuerte como ellas
                .filter(|(ambas, ..)| *ambas > 0.2 && *ambas > 0.35 * suena[base] && *ambas > 1.25 * suena[base + 12])
                .max_by(|p, q| p.0.total_cmp(&q.0));
            match mejor {
                None => vec![nota],
                Some((_, a, b)) => [a, b]
                    .map(|arriba| {
                        let mut real = Nota::nueva(nota.ini, nota.fin, nota.midi + arriba as i32);
                        real.fuerza = suena[base + arriba];
                        real
                    })
                    .to_vec(),
            }
        })
        .collect()
}

fn tecla(midi: i32) -> usize {
    (midi - PRIMERA_NOTA).clamp(0, NOTAS as i32 - 1) as usize
}

/// Activación promedio de cada tecla desde un instante.
fn presencia(activaciones: &Activaciones, desde: f64, cuadros: usize) -> [f64; NOTAS] {
    let q = ((desde * CUADROS_POR_SEGUNDO) as usize).min(activaciones.nota.len());
    let tramo = &activaciones.nota[q..(q + cuadros).min(activaciones.nota.len())];
    std::array::from_fn(|k| tramo.iter().map(|c| c[k] as f64).sum::<f64>() / tramo.len().max(1) as f64)
}

fn maximo(
    activacion: &[[f32; NOTAS]],
    cuadros: std::ops::Range<usize>,
    teclas: std::ops::RangeInclusive<usize>,
) -> f64 {
    let cuadros = cuadros.start.min(activacion.len())..cuadros.end.min(activacion.len());
    activacion[cuadros].iter().flat_map(|c| &c[teclas.clone()]).fold(0f32, |a, b| a.max(*b)) as f64
}
