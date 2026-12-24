//! Dónde golpeó la púa y con cuánta fuerza.

use crate::modelos::{Activaciones, CUADROS_POR_SEGUNDO, PRIMERA_NOTA};
use crate::senal::{flujo, mediana, mediana_movil, percentil, picos};
use crate::solo::{Curva, PASO};

/// Sobre este puntaje, un golpe corta la nota que venía sonando.
pub const ES_PUA: f64 = 0.80;

/// Un posible golpe de púa. Cerca de 1,2 es seguro; bajo 0,5 casi nunca lo es.
struct Golpe {
    t: f64,
    puntaje: f64,
}

pub struct Golpes {
    candidatos: Vec<Golpe>,
    /// Energía nueva en cada cuadro de 128 muestras a 22050 Hz.
    energia: Vec<f64>,
    /// La que trae una púa normal de esta grabación.
    tipica: f64,
}

impl Golpes {
    /// `x22`: mono a 22050 Hz.
    pub fn de(activaciones: &Activaciones, curva: &Curva, x22: &[f32]) -> Self {
        let ultimo = curva.t.len() - 1;
        let en_curva = |q: usize| ((q as f64 / CUADROS_POR_SEGUNDO / PASO).round_ties_even() as usize).min(ultimo);
        let ataque: Vec<f64> = (0..activaciones.ataque.len())
            .map(|q| {
                // la altura que vale es la que viene justo después del ataque
                [2, 4, 6]
                    .iter()
                    .filter_map(|d| {
                        let m = curva.midi[(en_curva(q) + d).min(ultimo)];
                        let k = m.round_ties_even() as i32 - PRIMERA_NOTA;
                        (m.is_finite() && (1..87).contains(&k)).then(|| {
                            activaciones.ataque[q][k as usize - 1..k as usize + 2].iter().fold(0f32, |a, b| a.max(*b))
                                as f64
                        })
                    })
                    .fold(0.0, f64::max)
            })
            .collect();
        // bajo 2,5 kHz: un bend mueve la energía de lugar pero no la crea, una púa sí
        let grave = flujo(x22, 117);
        let normal = mediana_movil(&grave, 121);
        let resalta: Vec<f64> = grave.iter().zip(&normal).map(|(f, m)| f / (m + 0.01)).collect();
        let hallados = picos(&ataque, 0.25, 4, 0.12);
        let energia = flujo(x22, 513);
        let tipica = energia_tipica(&hallados.iter().map(|&q| (ataque[q], cerca(&energia, q))).collect::<Vec<_>>());
        let mut golpes = Self { candidatos: Vec::new(), energia, tipica };
        for q in hallados {
            let mut puntaje = ataque[q] + (0.12 * (cerca(&resalta, q).max(0.1) / 4.0).log2()).clamp(-0.3, 0.3);
            // mucho más suave que las demás púas de la canción: lo más probable es que no sea una
            puntaje += 0.08 * golpes.energia(q).clamp(-3.0, 0.0);
            if en_pleno_bend(curva, en_curva(q)) {
                puntaje -= 0.22;
            }
            if sigue_la_altura(curva, en_curva(q)) {
                puntaje -= 0.05;
            }
            golpes.candidatos.push(Golpe { t: q as f64 / CUADROS_POR_SEGUNDO - 0.006, puntaje });
        }
        golpes
    }

    /// Segundos donde se oye un golpe de púa.
    pub fn puas(&self) -> Vec<f64> {
        self.candidatos.iter().filter(|g| g.puntaje > ES_PUA).map(|g| g.t).collect()
    }

    /// El mejor puntaje a menos de 60 ms; 0 si no hay ninguno.
    pub fn puntaje(&self, t: f64) -> f64 {
        self.candidatos.iter().filter(|g| (g.t - t).abs() < 0.06).map(|g| g.puntaje).fold(0.0, f64::max)
    }

    /// Cuánta energía entra en ese cuadro de las activaciones, en octavas respecto de una púa normal.
    pub fn energia(&self, cuadro: usize) -> f64 {
        ((cerca(&self.energia, cuadro) + 1e-4) / self.tipica).log2()
    }

    #[cfg(test)]
    pub fn solo_en(tiempos: &[f64]) -> Self {
        let candidatos = tiempos.iter().map(|&t| Golpe { t, puntaje: 1.2 }).collect();
        Self { candidatos, energia: Vec::new(), tipica: 1.0 }
    }
}

/// El máximo alrededor de un cuadro de las activaciones, que dura el doble que uno de energía.
fn cerca(x: &[f64], cuadro: usize) -> f64 {
    let c = 2 * cuadro;
    x[c.saturating_sub(5).min(x.len())..(c + 8).min(x.len())].iter().copied().fold(0.0, f64::max)
}

/// `candidatos`: (certeza de la red, energía).
fn energia_tipica(candidatos: &[(f64, f64)]) -> f64 {
    let seguros: Vec<f64> = candidatos.iter().filter(|(certeza, _)| *certeza > 0.88).map(|(_, e)| *e).collect();
    match (seguros.len(), candidatos.len()) {
        (5.., _) => mediana(&seguros) + 1e-4,
        (_, 1..) => percentil(&candidatos.iter().map(|(_, e)| *e).collect::<Vec<_>>(), 75.0) + 1e-4,
        _ => 1.0,
    }
}

fn sigue_la_altura(curva: &Curva, centro: usize) -> bool {
    let nivel = |desde: usize, hasta: usize| {
        let (desde, hasta) = (desde.min(curva.midi.len()), hasta.min(curva.midi.len()));
        let suenan: Vec<f64> = curva.midi[desde..hasta].iter().copied().filter(|m| m.is_finite()).collect();
        (!suenan.is_empty()).then(|| mediana(&suenan))
    };
    let antes = nivel(centro.saturating_sub(9), centro.saturating_sub(2).max(1));
    antes.zip(nivel(centro + 4, centro + 12)).is_some_and(|(a, b)| (a - b).abs() < 0.5)
}

/// Mientras la altura sube pareja, la red cree oír la nota siguiente aunque nadie haya tocado.
fn en_pleno_bend(curva: &Curva, centro: usize) -> bool {
    let ventana = &curva.midi[centro.saturating_sub(5)..(centro + 9).min(curva.midi.len())];
    if ventana.len() <= 8 || ventana.iter().any(|m| !m.is_finite()) {
        return false;
    }
    let suave = mediana_movil(ventana, 3);
    let pasos: Vec<f64> = suave.windows(2).map(|p| p[1] - p[0]).collect();
    let total: f64 = pasos.iter().sum();
    let que_se_mueven: Vec<f64> = pasos.iter().copied().filter(|d| d.abs() > 0.02).collect();
    let a_favor = que_se_mueven.iter().filter(|d| d.signum() == total.signum()).count();
    total.abs() > 0.35
        && pasos.iter().all(|d| d.abs() < 0.42)
        && a_favor as f64 / que_se_mueven.len().max(1) as f64 > 0.85
}
