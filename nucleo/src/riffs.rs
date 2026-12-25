//! Los riffs de una canción: los pedazos de guitarra que se repiten.
//!
//! Se compara la guitarra consigo misma, pulso contra pulso, y se eligen de a uno los pedazos que explican más canción
//! con menos que aprender. No depende de que los compases estén bien: un riff puede durar cualquier cantidad de beats.

use crate::modelos::{CUADROS_POR_SEGUNDO, Cuerdas, TECLAS_CUERDAS};
use crate::ritmo::Pulso;
use crate::senal::percentil;

/// Partes en que se divide cada beat para comparar.
const PARTES: usize = 4;
/// Desde qué parecido (de 0 a 1) es el mismo riff.
const EL_MISMO: f64 = 0.6;
/// Segundos que puede durar un riff.
const CORTO: f64 = 1.6;
const LARGO: f64 = 17.0;
/// Lo que cuesta, en beats, acordarse de que hay que tocarlo una vez más.
const OTRA_VEZ: f64 = 0.25;
/// Beats que tiene que ahorrar para que valga la pena separarlo.
const VALE_LA_PENA: f64 = 4.0;
const A_LO_MAS: usize = 12;

/// Un pedazo que se repite, contado en beats de la canción.
#[derive(Clone, Debug, PartialEq)]
pub struct Repetido {
    pub largo: usize,
    /// En qué beat parte cada vez, en orden.
    pub veces: Vec<usize>,
    /// Cuál de las veces se parece más a todas las demás.
    pub modelo: usize,
}

/// En el orden en que aparecen.
pub fn repetidos(cuerdas: &Cuerdas, pulso: &Pulso) -> Vec<Repetido> {
    let parecido = Parecido::de(cuerdas, pulso);
    let mut libres = vec![true; parecido.beats];
    let mut hallados = Vec::new();
    // primero los que vuelven varias veces: si no, media canción que se repite entera pasaría por un solo riff
    for veces in [3, 2] {
        while hallados.len() < A_LO_MAS {
            let Some(mejor) = parecido.mejor(&libres, pulso, veces) else { break };
            for b in &mejor.veces {
                libres[*b..b + mejor.largo].fill(false);
            }
            hallados.push(mejor);
        }
    }
    hallados.sort_by_key(|r| r.veces[0]);
    hallados
}

/// Cuánto se parece cada beat de la guitarra a los demás.
struct Parecido {
    beats: usize,
    /// En cuántos beats suena la guitarra, hasta cada uno.
    suenan: Vec<f64>,
    /// La energía de los beats, acumulada.
    energia: Vec<f64>,
    /// Para cada distancia, el producto de cada beat con el que está a esa distancia, acumulado.
    cruces: Vec<Vec<f64>>,
}

impl Parecido {
    fn de(cuerdas: &Cuerdas, pulso: &Pulso) -> Self {
        let beats = pulso.beats.len() - 1;
        let rasgos = rasgos(cuerdas, pulso, beats);
        let punto = |a: usize, b: usize| rasgos[a].iter().zip(&rasgos[b]).map(|(x, y)| (x * y) as f64).sum::<f64>();
        let propia: Vec<f64> = (0..beats).map(|b| punto(b, b)).collect();
        let tipica = percentil(&propia, 70.0);
        Self {
            beats,
            suenan: acumular(propia.iter().map(|e| if *e > 0.05 * tipica { 1.0 } else { 0.0 })),
            energia: acumular(propia.iter().copied()),
            cruces: (0..beats).map(|d| acumular((0..beats - d).map(|b| punto(b, b + d)))).collect(),
        }
    }

    /// De 0 a 1, cuánto se parecen los `largo` beats que parten en `a` a los que parten en `b`.
    fn entre(&self, a: usize, b: usize, largo: usize) -> f64 {
        let (a, b) = (a.min(b), a.max(b));
        let cruce = self.cruces[b - a][a + largo] - self.cruces[b - a][a];
        let norma = (self.energia[a + largo] - self.energia[a]) * (self.energia[b + largo] - self.energia[b]);
        if norma > 0.0 { cruce / norma.sqrt() } else { 0.0 }
    }

    /// El pedazo que explica más de lo que queda libre, si alguno vale la pena.
    fn mejor(&self, libres: &[bool], pulso: &Pulso, al_menos: usize) -> Option<Repetido> {
        let ocupados = acumular(libres.iter().map(|libre| if *libre { 0.0 } else { 1.0 }));
        let compas = compas_mas_comun(pulso);
        let beat = 60.0 / pulso.bpm;
        let (corto, largo) = ((CORTO / beat).ceil() as usize, (LARGO / beat) as usize);
        let mut mejor: Option<(f64, Repetido)> = None;
        for largo in corto.max(2)..=largo.min(self.beats / 2) {
            let cabe = |b: usize| b + largo <= self.beats && ocupados[b + largo] == ocupados[b];
            let suena = |b: usize| self.suenan[b + largo] - self.suenan[b];
            for parte in (0..=self.beats - largo).filter(|b| cabe(*b)) {
                if suena(parte) < 0.6 * largo as f64 {
                    continue;
                }
                let mut parecidas: Vec<(usize, f64)> = (0..=self.beats - largo)
                    .filter(|b| *b != parte && cabe(*b))
                    .map(|b| (b, self.entre(parte, b, largo)))
                    .filter(|(_, p)| *p >= EL_MISMO)
                    .collect();
                if parecidas.is_empty() {
                    continue;
                }
                parecidas.sort_by(|a, b| b.1.total_cmp(&a.1));
                let mut veces = vec![(parte, 1.0)];
                for (b, p) in parecidas {
                    if veces.iter().all(|(otra, _)| b.abs_diff(*otra) >= largo) {
                        veces.push((b, p));
                    }
                }
                if veces.len() < al_menos {
                    continue;
                }
                let explica: f64 = veces.iter().map(|(b, p)| suena(*b) * p * p).sum();
                // los compases a veces vienen mal, así que solo desempatan
                let en_el_uno = if pulso.unos.contains(&parte) { 1.0 } else { 0.0 };
                let compases_enteros = if largo % compas == 0 { 1.0 } else { 0.0 };
                let gana = explica - largo as f64 - OTRA_VEZ * veces.len() as f64 + en_el_uno + compases_enteros;
                if gana > mejor.as_ref().map_or(VALE_LA_PENA, |(g, _)| *g) {
                    let mut veces: Vec<usize> = veces.into_iter().map(|(b, _)| b).collect();
                    veces.sort_unstable();
                    mejor = Some((gana, Repetido { largo, veces, modelo: 0 }));
                }
            }
        }
        let (_, mut mejor) = mejor?;
        // el final suele variar de una vez a otra: si vuelve a partir un beat después, ese beat también es del riff
        let seguidas = |de: usize| mejor.veces.windows(2).filter(|p| p[1] - p[0] == de).count();
        if seguidas(mejor.largo) < seguidas(mejor.largo + 1) && mejor.veces.last()? + mejor.largo < self.beats {
            mejor.largo += 1;
        }
        let a_las_demas =
            |v: usize| -> f64 { mejor.veces.iter().map(|b| self.entre(mejor.veces[v], *b, mejor.largo)).sum() };
        mejor.modelo = (0..mejor.veces.len()).max_by(|a, b| a_las_demas(*a).total_cmp(&a_las_demas(*b)))?;
        Some(mejor)
    }
}

fn compas_mas_comun(pulso: &Pulso) -> usize {
    let largos: Vec<usize> = pulso.unos.windows(2).map(|p| p[1] - p[0]).collect();
    largos.iter().copied().max_by_key(|l| largos.iter().filter(|o| *o == l).count()).unwrap_or(4)
}

/// Suma hasta cada posición; empieza en 0 y trae un elemento más.
fn acumular(valores: impl Iterator<Item = f64>) -> Vec<f64> {
    let mut suma = 0.0;
    std::iter::once(0.0)
        .chain(valores.map(|v| {
            suma += v;
            suma
        }))
        .collect()
}

/// Qué notas parten en cada pedacito de cada beat y, con menos peso, cuáles suenan.
fn rasgos(cuerdas: &Cuerdas, pulso: &Pulso, beats: usize) -> Vec<Vec<f32>> {
    const SONANDO: f32 = 0.3;
    let ancho = PARTES * 2 * TECLAS_CUERDAS;
    let mut rasgos = vec![vec![0f32; ancho]; beats];
    for (q, (suena, parte)) in cuerdas.suena.iter().zip(&cuerdas.parte).enumerate() {
        let lugar = pulso.en_beats(q as f64 / CUADROS_POR_SEGUNDO) * PARTES as f64;
        if lugar < 0.0 {
            continue;
        }
        // entre dos pedacitos, cuenta para los dos: nadie toca exacto
        let (antes, pasado) = (lugar as usize, lugar.fract() as f32);
        for (pedacito, peso) in [(antes, 1.0 - pasado), (antes + 1, pasado)] {
            let Some(beat) = rasgos.get_mut(pedacito / PARTES) else { continue };
            let beat = &mut beat[pedacito % PARTES * 2 * TECLAS_CUERDAS..][..2 * TECLAS_CUERDAS];
            for k in 0..TECLAS_CUERDAS {
                beat[k] = beat[k].max(parte[k] * peso);
                let s = &mut beat[TECLAS_CUERDAS + k];
                *s = s.max(SONANDO * suena[k] * peso);
            }
        }
    }
    rasgos
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// 120 bpm en 4/4, con las notas que se piden: (beat, altura).
    fn cancion(beats: usize, notas: &[(f64, usize)]) -> (Cuerdas, Pulso) {
        let pulso = Pulso {
            beats: (0..=beats).map(|b| b as f64 * 0.5).collect(),
            unos: (0..beats).step_by(4).collect(),
            bpm: 120.0,
        };
        let cuadros = (beats as f64 * 0.5 * CUADROS_POR_SEGUNDO) as usize;
        let mut cuerdas =
            Cuerdas { suena: vec![[0.0; TECLAS_CUERDAS]; cuadros], parte: vec![[0.0; TECLAS_CUERDAS]; cuadros] };
        for &(beat, tecla) in notas {
            let q = (beat * 0.5 * CUADROS_POR_SEGUNDO).round() as usize;
            cuerdas.parte[q][tecla] = 0.9;
            cuerdas.suena[q..(q + 15).min(cuadros)].iter_mut().for_each(|c| c[tecla] = 0.9);
        }
        (cuerdas, pulso)
    }

    const UNO: [(f64, usize); 7] = [(0.0, 12), (0.5, 12), (1.0, 19), (2.0, 15), (2.5, 12), (4.0, 17), (6.5, 22)];
    const OTRO: [(f64, usize); 6] = [(0.0, 20), (1.0, 27), (1.5, 25), (2.0, 24), (3.0, 20), (3.5, 29)];

    fn desde(riff: &[(f64, usize)], beat: usize) -> impl Iterator<Item = (f64, usize)> {
        riff.iter().map(move |(b, tecla)| (b + beat as f64, *tecla))
    }

    #[test]
    fn encuentra_cada_riff_y_donde_va() {
        // uno de dos compases, cuatro veces; otro de un compás, tres; y vuelve el primero
        let partes = [0, 8, 16, 24, 44].into_iter().flat_map(|b| desde(&UNO, b));
        let notas: Vec<_> = partes.chain([32, 36, 40].into_iter().flat_map(|b| desde(&OTRO, b))).collect();
        let (cuerdas, pulso) = cancion(56, &notas);
        let hallados = repetidos(&cuerdas, &pulso);
        let que: Vec<_> = hallados.iter().map(|r| (r.largo, r.veces.clone())).collect();
        assert_eq!(que, [(8, vec![0, 8, 16, 24, 44]), (4, vec![32, 36, 40])]);
    }

    #[test]
    fn lo_que_no_se_repite_no_es_un_riff() {
        let notas: Vec<_> = (0..40).map(|k| (k as f64, 5 + (k * k * 7 + k) % 47)).collect();
        let (cuerdas, pulso) = cancion(40, &notas);
        assert_eq!(repetidos(&cuerdas, &pulso), []);
    }

    #[test]
    fn el_silencio_no_es_un_riff() {
        let (cuerdas, pulso) = cancion(64, &[]);
        assert_eq!(repetidos(&cuerdas, &pulso), []);
    }
}
