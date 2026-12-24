//! Pulso, compases y cuantización.

use serde::{Deserialize, Serialize};

use crate::digitacion::simultaneas;
use crate::nota::Nota;
use crate::senal::{interpolar, mediana};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pulso {
    /// Segundos de cada beat.
    pub beats: Vec<f64>,
    /// Índices de los beats donde parte un compás. El primero siempre es 0.
    pub unos: Vec<usize>,
    pub bpm: f64,
}

impl Pulso {
    /// Ordena lo que entrega el detector: rellena beats perdidos, quita el temblor y regulariza compases.
    pub fn de(beats: &[f64], unos: &[f64], dur: f64) -> Self {
        let de_120: Vec<f64> = (0..=(dur * 2.0).ceil() as usize).map(|i| i as f64 * 0.5).collect();
        let hay_pulso = beats.len() >= 4;
        let beats = alisar(&completar(if hay_pulso { beats } else { &de_120 }, dur));
        let periodo = periodo(&beats);
        let mut unos = compases(&beats, if hay_pulso { unos } else { &[] }, periodo);
        if unos.first() != Some(&0) {
            unos.insert(0, 0); // anacrusa: un compás incompleto al principio
        }
        Self { beats, unos, bpm: 60.0 / periodo }
    }

    /// (primer beat, cuántos beats) de cada compás.
    pub fn compases(&self) -> Vec<(usize, usize)> {
        let fin = (self.beats.len() - 1).max(1);
        let sigue = self.unos.iter().skip(1).copied().chain([fin]);
        self.unos.iter().zip(sigue).filter(|(a, b)| *b > **a).map(|(a, b)| (*a, b - a)).collect()
    }

    /// Un momento contado en beats, con fracción. Fuera de rango sigue al mismo paso.
    pub fn en_beats(&self, t: f64) -> f64 {
        let i = self.beats.partition_point(|b| *b <= t).clamp(1, self.beats.len() - 1);
        let (a, b) = (self.beats[i - 1], self.beats[i]);
        (i - 1) as f64 + (t - a) / (b - a)
    }

    /// Lo contrario de [`Pulso::en_beats`].
    pub fn segundo(&self, en_beats: f64) -> f64 {
        let i = (en_beats.max(0.0) as usize).min(self.beats.len() - 2);
        self.beats[i] + (en_beats - i as f64) * (self.beats[i + 1] - self.beats[i])
    }

    /// Qué beat del compás es (desde 0) y cuántos beats tiene ese compás.
    pub fn lugar_en_el_compas(&self, beat: usize) -> (usize, usize) {
        let compas = self.unos.partition_point(|u| *u <= beat).saturating_sub(1);
        let parte = self.unos.get(compas).copied().unwrap_or(0);
        let sigue = self.unos.get(compas + 1).copied().unwrap_or(self.beats.len().max(parte + 1));
        (beat - parte, sigue - parte)
    }

    /// El pulso visto desde un tramo: los segundos parten en `desde` y sobra a lo más un beat por lado.
    pub fn recortar(&self, desde: f64, hasta: f64) -> Self {
        let primero = self.beats.partition_point(|b| *b <= desde).saturating_sub(1);
        let ultimo = self.beats.partition_point(|b| *b < hasta).min(self.beats.len() - 1);
        let mut unos: Vec<usize> =
            self.unos.iter().filter(|u| (primero..ultimo).contains(*u)).map(|u| u - primero).collect();
        if unos.first() != Some(&0) {
            unos.insert(0, 0);
        }
        Self { beats: self.beats[primero..=ultimo].iter().map(|b| b - desde).collect(), unos, bpm: self.bpm }
    }
}

fn periodo(beats: &[f64]) -> f64 {
    mediana(&beats.windows(2).map(|p| p[1] - p[0]).collect::<Vec<_>>())
}

fn completar(beats: &[f64], dur: f64) -> Vec<f64> {
    let periodo = periodo(beats);
    let mut completos = vec![beats[0]];
    for &beat in &beats[1..] {
        let ultimo = completos[completos.len() - 1];
        let hueco = beat - ultimo;
        if hueco < 0.5 * periodo {
            continue;
        }
        let pasos = if hueco < 8.0 * periodo { (hueco / periodo).round_ties_even().max(1.0) as usize } else { 1 };
        completos.extend((1..=pasos).map(|i| ultimo + hueco * i as f64 / pasos as f64));
    }
    let mut antes: Vec<f64> =
        (1..).map(|i| completos[0] - i as f64 * periodo).take_while(|t| *t > -0.5 * periodo).collect();
    antes.reverse();
    antes.extend(completos);
    while antes[antes.len() - 1] < dur + periodo {
        antes.push(antes[antes.len() - 1] + periodo);
    }
    antes
}

/// Los detectores entregan los beats con 10 o 20 ms de temblor; el pulso de verdad cambia suave.
fn alisar(beats: &[f64]) -> Vec<f64> {
    const VECINOS: usize = 5;
    (0..beats.len())
        .map(|k| {
            let puntos: Vec<(f64, f64)> = (k.saturating_sub(VECINOS)..(k + VECINOS + 1).min(beats.len()))
                .map(|i| (i as f64 - k as f64, beats[i]))
                .collect();
            let mut recta = ajustar_recta(&puntos);
            let buenos: Vec<(f64, f64)> =
                puntos.iter().copied().filter(|(x, y)| (y - recta.0 - recta.1 * x).abs() <= 0.03).collect();
            if buenos.len() < puntos.len() && buenos.len() > 4 {
                recta = ajustar_recta(&buenos);
            }
            if (recta.0 - beats[k]).abs() < 0.06 { recta.0 } else { beats[k] }
        })
        .collect()
}

/// (valor en 0, pendiente) por mínimos cuadrados.
fn ajustar_recta(puntos: &[(f64, f64)]) -> (f64, f64) {
    let n = puntos.len() as f64;
    let (mx, my) = puntos.iter().fold((0.0, 0.0), |(a, b), (x, y)| (a + x / n, b + y / n));
    let (sxy, sxx) = puntos.iter().fold((0.0, 0.0), |(a, b), (x, y)| (a + (x - mx) * (y - my), b + (x - mx).powi(2)));
    let pendiente = if sxx > 0.0 { sxy / sxx } else { 0.0 };
    (my - pendiente * mx, pendiente)
}

fn compases(beats: &[f64], unos: &[f64], periodo: f64) -> Vec<usize> {
    let mut hallados: Vec<usize> = unos
        .iter()
        .filter_map(|u| {
            let i = (0..beats.len()).min_by(|a, b| (beats[*a] - u).abs().total_cmp(&(beats[*b] - u).abs()))?;
            ((beats[i] - u).abs() < 0.4 * periodo).then_some(i)
        })
        .collect();
    hallados.sort_unstable();
    hallados.dedup();
    if hallados.len() < 2 {
        let fase = hallados.first().map_or(0, |u| u % 4);
        return (fase..beats.len()).step_by(4).collect();
    }
    let largos: Vec<usize> = hallados.windows(2).map(|p| p[1] - p[0]).collect();
    let comun = (1..=largos.iter().copied().max().unwrap_or(4))
        .rev()
        .max_by_key(|l| largos.iter().filter(|x| *x == l).count())
        .unwrap_or(4);
    if comun == 2 {
        // en tab, una canción en compases de 2 se lee mejor de a 4
        return (hallados[0] % 4..beats.len()).step_by(4).collect();
    }
    let mut completos = vec![hallados[0]];
    for par in hallados.windows(2) {
        // un compás del doble o triple de largo suele ser un "uno" perdido, no un cambio de compás
        if (par[1] - par[0]).is_multiple_of(comun) {
            completos.extend((par[0] + comun..par[1]).step_by(comun));
        }
        completos.push(par[1]);
    }
    let mut antes: Vec<usize> = (1..).map_while(|i| completos[0].checked_sub(i * comun)).collect();
    antes.reverse();
    antes.extend(completos);
    while antes[antes.len() - 1] + comun < beats.len() {
        antes.push(antes[antes.len() - 1] + comun);
    }
    antes
}

// ---------------------------------------------------------------- cuantización

/// Algo que suena, o un silencio, dentro de un beat.
#[derive(Clone, Debug, PartialEq)]
pub struct Evento {
    /// Largo en ranuras del beat.
    pub largo: usize,
    /// Índices de las notas; vacío es silencio.
    pub notas: Vec<usize>,
    /// Es la prolongación de lo que ya venía sonando.
    pub sigue: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Beat {
    /// En cuántas ranuras se divide: 1, 2, 3, 4, 6 u 8.
    pub division: usize,
    pub eventos: Vec<Evento>,
}

/// Qué tan rebuscada es cada división; se usa la más simple que explique lo que se oyó.
const DIVISIONES: [(usize, f64); 6] = [(1, 0.0), (2, 0.25), (4, 0.7), (3, 1.1), (6, 1.9), (8, 2.4)];

/// Lleva cada nota a la grilla, beat por beat.
pub fn cuantizar(notas: &[Nota], pulso: &Pulso) -> Vec<Beat> {
    let total = pulso.beats.len() - 1;
    let eje: Vec<f64> = (0..=total).map(|i| i as f64).collect();
    let ataques = simultaneas(notas);
    // el guitarrista, o el detector, puede ir unos milisegundos corrido del pulso, siempre lo mismo
    let grilla = (-9..=9)
        .map(|i| i as f64 * 0.005)
        .map(|corrimiento| {
            let g = Grilla::ajustar(notas, &ataques, pulso, &eje, corrimiento);
            (g.costo + corrimiento.abs() * 25.0, g)
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .expect("hay 19 corrimientos")
        .1;

    let mut beats: Vec<Beat> = grilla.divisiones.iter().map(|d| Beat { division: *d, eventos: Vec::new() }).collect();
    let mut puntos: Vec<(usize, usize)> = grilla.ataques.iter().map(|(p, _)| *p).collect();
    puntos.push((total, 0));
    if puntos[0] != (0, 0) {
        llenar(&mut beats, (0, 0), puntos[0], &[]);
    }
    let periodo = 60.0 / pulso.bpm;
    let en_beats =
        |(b, q): (usize, usize)| b as f64 + if b < total { q as f64 / grilla.divisiones[b] as f64 } else { 0.0 };
    for ((punto, ataque), &siguiente) in grilla.ataques.iter().zip(&puntos[1..]) {
        let fin = ataque
            .iter()
            .map(|&i| interpolar(notas[i].fin - grilla.corrimiento, &pulso.beats, &eje))
            .fold(f64::MIN, f64::max);
        let mut corte = siguiente;
        // la nota se estira hasta la siguiente, salvo que haya un silencio de verdad
        if en_beats(siguiente) - fin > (0.12 / periodo).max(0.3) && fin > en_beats(*punto) {
            let beat = (fin as usize).min(total - 1);
            let division = grilla.divisiones[beat];
            let ranura = ((fin - beat as f64) * division as f64 - 0.25).ceil() as usize;
            let mut candidato = if ranura >= division { (beat + 1, 0) } else { (beat, ranura) };
            if candidato <= *punto {
                let (b, q) = *punto;
                candidato = if q + 1 < grilla.divisiones[b] { (b, q + 1) } else { (b + 1, 0) };
            }
            corte = candidato.min(siguiente);
        }
        llenar(&mut beats, *punto, corte, ataque);
        if corte < siguiente {
            llenar(&mut beats, corte, siguiente, &[]);
        }
    }
    beats
}

struct Grilla {
    costo: f64,
    corrimiento: f64,
    divisiones: Vec<usize>,
    /// ((beat, ranura), notas que atacan ahí)
    ataques: Vec<((usize, usize), Vec<usize>)>,
}

impl Grilla {
    fn ajustar(notas: &[Nota], grupos: &[Vec<usize>], pulso: &Pulso, eje: &[f64], corrimiento: f64) -> Self {
        let total = eje.len() - 1;
        let periodo = 60.0 / pulso.bpm;
        let mut por_beat: Vec<Vec<(f64, &Vec<usize>)>> = vec![Vec::new(); total];
        for grupo in grupos {
            let inicio = grupo.iter().map(|&i| notas[i].ini).sum::<f64>() / grupo.len() as f64;
            let posicion = interpolar(inicio - corrimiento, &pulso.beats, eje);
            let mut beat = posicion as usize;
            // apenas antes del beat siguiente: es de ese
            if posicion - beat as f64 > 0.92 && beat + 1 < total {
                beat += 1;
            }
            let beat = beat.min(total - 1);
            por_beat[beat].push(((posicion - beat as f64).max(0.0), grupo));
        }
        let mut grilla = Self { costo: 0.0, corrimiento, divisiones: Vec::new(), ataques: Vec::new() };
        for (beat, ataques) in por_beat.iter().enumerate() {
            let ranura = |fase: f64, division: usize| (fase * division as f64).round_ties_even() as usize;
            let costo = |division: usize, rebuscada: f64| {
                let ranuras: Vec<usize> = ataques.iter().map(|(f, _)| ranura(*f, division)).collect();
                let error: f64 = ataques
                    .iter()
                    .zip(&ranuras)
                    .map(|((f, _), r)| ((f - *r as f64 / division as f64) * periodo / 0.025).powi(2) / 2.0)
                    .sum();
                let choques = ranuras.windows(2).filter(|p| p[0] == p[1]).count() as f64
                    + 0.9 * ranuras.iter().filter(|r| **r >= division).count() as f64;
                error + rebuscada * (1.0 + 0.35 * ranuras.len() as f64) + 6.0 * choques
            };
            let (minimo, division) = DIVISIONES
                .iter()
                .map(|(d, r)| (costo(*d, *r), *d))
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .expect("hay divisiones");
            grilla.costo += minimo;
            grilla.divisiones.push(division);
            let mut usadas: Vec<(usize, &Vec<usize>)> = Vec::new();
            for (fase, grupo) in ataques {
                let r = ranura(*fase, division).min(division - 1);
                match usadas.iter_mut().find(|(q, _)| *q == r) {
                    // dos ataques en la misma ranura: queda el que tenga más notas
                    Some(ocupada) if grupo.len() > ocupada.1.len() => ocupada.1 = grupo,
                    Some(_) => {}
                    None => usadas.push((r, grupo)),
                }
            }
            usadas.sort_by_key(|(r, _)| *r);
            grilla.ataques.extend(usadas.into_iter().map(|(r, g)| ((beat, r), g.clone())));
        }
        grilla
    }
}

fn llenar(beats: &mut [Beat], desde: (usize, usize), hasta: (usize, usize), notas: &[usize]) {
    let (mut beat, mut ranura) = desde;
    let mut primero = true;
    while (beat, ranura) < hasta && beat < beats.len() {
        let tope = if beat == hasta.0 { hasta.1 } else { beats[beat].division };
        if tope > ranura {
            let sigue = !notas.is_empty() && !primero;
            beats[beat].eventos.push(Evento { largo: tope - ranura, notas: notas.to_vec(), sigue });
            primero = false;
        }
        (beat, ranura) = (beat + 1, 0);
    }
}
