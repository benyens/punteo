//! Una guitarra de mentira para oír una frase antes de tocarla.

use std::f64::consts::TAU;

use crate::SR;
use crate::nota::Nota;

const CAIDA: f64 = 0.05;

/// Mono a [`SR`]. Los segundos de las notas parten en 0. Suena una nota a la vez, como en un solo.
pub fn sonar(notas: &[Nota], cents: f64, dur: f64) -> Vec<f32> {
    let mut salida = vec![0f32; (dur * SR as f64) as usize];
    let mut previa = None;
    for (i, nota) in notas.iter().enumerate() {
        let sigue = notas.get(i + 1).map_or(dur, |n| n.ini);
        let viene_de = previa.filter(|_| nota.slide);
        pulsar(&mut salida, nota, viene_de, nota.fin.min(sigue), cents);
        previa = Some(nota.suena_al_terminar());
    }
    // apenas saturada: le da cuerpo y parejo sin embarrar los bends
    salida.iter_mut().for_each(|v| *v = (*v * 1.8).tanh());
    salida
}

/// Un golpe de metrónomo. Con acento es más agudo, para distinguir dónde parte el compás.
pub fn clic(acento: bool) -> Vec<f32> {
    let tono = if acento { 1760.0 } else { 1175.0 };
    (0..SR / 20)
        .map(|i| {
            let t = i as f64 / SR as f64;
            let cuerpo = (TAU * tono * t).sin() + 0.4 * (TAU * 2.76 * tono * t).sin() * (-t * 300.0).exp();
            ((t / 0.0005).min(1.0) * (-t * 90.0).exp() * cuerpo) as f32
        })
        .collect()
}

fn pulsar(salida: &mut [f32], nota: &Nota, viene_de: Option<f64>, fin: f64, cents: f64) {
    const ARMONICOS: usize = 14;
    /// A qué fracción de la cuerda cae la púa.
    const PUA: f64 = 0.14;
    let sr = SR as f64;
    let (desde, total) = ((nota.ini * sr) as usize, ((fin - nota.ini).max(0.03) * sr) as usize);
    let hercios = |midi: f64| 440.0 * 2f64.powf((midi - 69.0 + cents / 100.0) / 12.0);
    let brillo: f64 = if nota.ligada || nota.slide { 0.75 } else { 1.0 };
    let base = hercios(nota.midi as f64);
    let fuerzas: Vec<(f64, f64)> = (1..=ARMONICOS)
        .take_while(|h| *h as f64 * base < 5500.0) // lo que deja pasar un parlante de guitarra
        .map(|h| {
            let h = h as f64;
            let fuerza = (std::f64::consts::PI * h * PUA).sin().abs() / h.powf(1.25) * brillo.powf(h);
            // las agudas y los armónicos altos se apagan antes
            (fuerza, (0.35 + 0.22 * h) * (base / 220.0).sqrt())
        })
        .collect();
    let mut fase = 0.0;
    for (i, v) in salida.iter_mut().skip(desde).take(total + (CAIDA * sr) as usize).enumerate() {
        let t = i as f64 / sr;
        let mut midi = nota.midi as f64 + semitonos(&nota.curva, t);
        if let Some(antes) = viene_de {
            midi += (antes - midi) * (1.0 - t / 0.06).max(0.0);
        }
        if nota.vibrato {
            midi += 0.22 * ((t - 0.25) / 0.2).clamp(0.0, 1.0) * (TAU * 5.4 * t).sin();
        }
        fase += TAU * hercios(midi) / sr;
        let ataque = (t / if brillo < 1.0 { 0.012 } else { 0.003 }).min(1.0);
        let apaga = 1.0 - ((i as f64 - total as f64) / (CAIDA * sr)).clamp(0.0, 1.0);
        let onda: f64 =
            fuerzas.iter().enumerate().map(|(h, (f, cae))| f * (-cae * t).exp() * (fase * (h + 1) as f64).sin()).sum();
        *v += (0.6 * ataque * apaga * onda) as f32;
    }
}

fn semitonos(curva: &[(f64, f64)], t: f64) -> f64 {
    let i = curva.partition_point(|(cuando, _)| *cuando <= t);
    match (i.checked_sub(1).map(|i| curva[i]), curva.get(i)) {
        (Some((a, desde)), Some((b, hasta))) => desde + (hasta - desde) * (t - a) / (b - a),
        (Some((_, ultimo)), None) => ultimo,
        (None, Some((_, primero))) => *primero,
        (None, None) => 0.0,
    }
}
