//! Notas dobles, triples y acordes dentro de un solo.
//!
//! El motor de solos sigue una sola altura: sabe de bends, vibratos y ligados, pero no de dos cuerdas a la
//! vez. La red de cuerdas oye cuáles suenan y cuándo parte cada una. Aquí se juntan: de la red salen qué
//! notas hay y cuándo; del motor de solos, cómo se tocó cada una.

use crate::modelos::{CUADROS_POR_SEGUNDO, Cuerdas, PRIMERA_CUERDA, TECLAS_CUERDAS};
use crate::nota::Nota;
use crate::senal::percentil;

/// Desde aquí la red está segura de que partió una nota.
const PARTE: f64 = 0.5;
/// Si el motor de solos oyó la misma, basta con que a la red le haya parecido.
const PARECE_QUE_PARTE: f64 = 0.2;
const SUENA: f32 = 0.3;
/// La red solo conoce bends sintéticos: a una nota doblada que no vio partir se le cree si al menos la oye sonar.
const DOBLADA_SUENA: f64 = 0.4;
/// Segundos entre lo que dice una y lo que dice la otra para que sean la misma nota.
const LA_MISMA: f64 = 0.07;
/// Notas que parten con menos segundos de diferencia son del mismo ataque.
const A_LA_VEZ: f64 = 0.05;
/// Cuadros seguidos sin señal que hacen falta para dar la nota por terminada.
const PACIENCIA: usize = 6;

/// Al mover la mano con mucha distorsión suenan cuerdas al aire. Se reconocen porque quedan más de estos
/// semitonos por debajo de lo que se viene tocando.
const RUIDO_DE_LA_MANO: f64 = 13.0;

/// `solo`: la línea de una nota a la vez, en orden.
pub fn juntar(solo: Vec<Nota>, cuerdas: &Cuerdas, mas_grave: i32) -> Vec<Nota> {
    let mut oidas = partidas(cuerdas, mas_grave, PARECE_QUE_PARTE);
    let mut notas: Vec<Nota> = Vec::with_capacity(oidas.len());
    for mut nota in solo {
        let alturas = nota.midi..=nota.midi + nota.bend.round() as i32;
        let distancia = |oida: &Nota| (oida.ini - nota.ini).abs();
        let gemela = (0..oidas.len())
            .filter(|&i| distancia(&oidas[i]) < LA_MISMA && alturas.contains(&oidas[i].midi))
            .min_by(|&i, &j| distancia(&oidas[i]).total_cmp(&distancia(&oidas[j])));
        if let Some(i) = gemela {
            let oida = oidas.remove(i);
            nota.ini = oida.ini.min(nota.fin - 1.0 / CUADROS_POR_SEGUNDO);
            nota.fuerza = seguridad(oida.fuerza);
        } else if nota.bend == 0.0 || presencia(&nota, cuerdas) < DOBLADA_SUENA {
            continue;
        }
        notas.push(nota);
    }
    oidas.retain(|oida| oida.fuerza > PARTE && !es_ruido(oida, &notas));
    let del_solo = notas.len();
    // de la más segura a la menos: dos notas a un semitono no se tocan juntas, y vale la primera
    oidas.sort_by(|a, b| b.fuerza.total_cmp(&a.fuerza));
    for oida in oidas {
        if notas.iter().any(|n| (n.ini - oida.ini).abs() < A_LA_VEZ && (n.midi - oida.midi).abs() == 1) {
            continue;
        }
        let mut sonando = notas[..del_solo].iter_mut().filter(|n| n.ini - 0.03 <= oida.ini && oida.ini < n.fin);
        match sonando.find(|n| es_de_paso(&oida, n) || n.midi == oida.midi) {
            Some(n) if es_de_paso(&oida, n) || oida.fuerza < 0.6 || oida.ini - n.ini < LA_MISMA => continue,
            // la misma nota otra vez: el motor de solos no notó el segundo ataque
            Some(n) => n.fin = oida.ini,
            None => {}
        }
        // las cuerdas de un acorde parten corridas unos milisegundos: se escriben juntas
        let del_ataque = notas.iter().map(|n| n.ini).filter(|ini| (ini - oida.ini).abs() < A_LA_VEZ);
        let ini = del_ataque.min_by(|a, b| (a - oida.ini).abs().total_cmp(&(b - oida.ini).abs())).unwrap_or(oida.ini);
        notas.push(Nota { ini, fuerza: seguridad(oida.fuerza), ..oida });
    }
    notas.sort_by(|a, b| a.ini.total_cmp(&b.ini).then(a.midi.cmp(&b.midi)));
    notas
}

/// La red se cree de más: de las notas a las que les da 0.65, la mitad está mal.
fn seguridad(parte: f64) -> f64 {
    parte.powf(1.6)
}

/// Un bend pasa por otras alturas, y un vibrato vuelve a la suya: no son notas nuevas.
fn es_de_paso(oida: &Nota, sonando: &Nota) -> bool {
    let recorre = sonando.midi - 1..=sonando.midi + sonando.bend.ceil() as i32 + 1;
    (sonando.bend > 0.0 || sonando.vibrato) && recorre.contains(&oida.midi) && oida.fuerza < 0.8
}

/// Suena sola, muy por debajo del resto, y el motor de solos no la oyó.
fn es_ruido(oida: &Nota, solo: &[Nota]) -> bool {
    let cerca = |segundos: f64| solo.iter().filter(move |n| (n.ini - oida.ini).abs() < segundos);
    let alturas: Vec<f64> = cerca(3.0).map(|n| n.midi as f64).collect();
    alturas.len() > 1
        && percentil(&alturas, 20.0) - oida.midi as f64 > RUIDO_DE_LA_MANO
        && cerca(A_LA_VEZ).next().is_none()
}

/// Todo lo que la red de cuerdas está segura de haber oído.
pub fn oidas(cuerdas: &Cuerdas) -> Vec<Nota> {
    partidas(cuerdas, PRIMERA_CUERDA, PARTE)
}

/// Cada máximo de `parte` es una nota, y dura mientras `suena`.
fn partidas(cuerdas: &Cuerdas, mas_grave: i32, umbral: f64) -> Vec<Nota> {
    let cuadros = cuerdas.parte.len();
    let mut notas = Vec::new();
    for k in (mas_grave - PRIMERA_CUERDA).max(0) as usize..TECLAS_CUERDAS {
        let parte = |q: usize| cuerdas.parte.get(q).map_or(0.0, |c| c[k] as f64);
        let mut ultima = None;
        for q in 0..cuadros {
            let antes = if q > 0 { parte(q - 1) } else { 0.0 };
            if parte(q) <= umbral || parte(q) < antes || parte(q) <= parte(q + 1) || ultima.is_some_and(|u| q - u < 4) {
                continue;
            }
            ultima = Some(q);
            let (mut fin, mut sin_senal) = (q + 2, 0);
            while fin < cuadros && sin_senal < PACIENCIA {
                sin_senal = if cuerdas.suena[fin][k] < SUENA { sin_senal + 1 } else { 0 };
                fin += 1;
            }
            let segundo = |cuadro: usize| cuadro as f64 / CUADROS_POR_SEGUNDO;
            let mut nota = Nota::nueva(segundo(q), segundo(fin - sin_senal), k as i32 + PRIMERA_CUERDA);
            nota.fuerza = parte(q);
            notas.push(nota);
        }
    }
    notas.sort_by(|a, b| a.ini.total_cmp(&b.ini).then(a.midi.cmp(&b.midi)));
    notas
}

/// Qué tan segura está la red de que la nota suena, promediada en lo que dura.
fn presencia(nota: &Nota, cuerdas: &Cuerdas) -> f64 {
    let desde = (nota.ini * CUADROS_POR_SEGUNDO) as usize + 1;
    let hasta = ((nota.fin * CUADROS_POR_SEGUNDO) as usize).max(desde + 2).min(cuerdas.suena.len());
    let tecla = |midi: i32| (midi - PRIMERA_CUERDA).clamp(0, TECLAS_CUERDAS as i32 - 1) as usize;
    let teclas = tecla(nota.midi - 1)..=tecla(nota.midi + nota.bend.ceil() as i32 + 1);
    let cuadros = cuerdas.suena.get(desde..hasta).unwrap_or(&[]);
    let suma: f64 = cuadros.iter().map(|c| c[teclas.clone()].iter().fold(0f32, |a, b| a.max(*b)) as f64).sum();
    suma / cuadros.len().max(1) as f64
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Lo que diría la red de estas notas: (inicio, fin, altura, qué tan segura está de que parten).
    fn oye(notas: &[(f64, f64, i32, f32)]) -> Cuerdas {
        let cuadros = 4 * CUADROS_POR_SEGUNDO as usize;
        let mut cuerdas =
            Cuerdas { suena: vec![[0.0; TECLAS_CUERDAS]; cuadros], parte: vec![[0.0; TECLAS_CUERDAS]; cuadros] };
        for &(ini, fin, midi, parte) in notas {
            let (q, tecla) = ((ini * CUADROS_POR_SEGUNDO).round() as usize, (midi - PRIMERA_CUERDA) as usize);
            cuerdas.parte[q][tecla] = parte;
            cuerdas.suena[q..(fin * CUADROS_POR_SEGUNDO) as usize].iter_mut().for_each(|c| c[tecla] = 0.9);
        }
        cuerdas
    }

    fn alturas(notas: &[Nota]) -> Vec<i32> {
        notas.iter().map(|n| n.midi).collect()
    }

    #[test]
    fn completa_las_dobles_y_las_triples() {
        let solo = vec![Nota::nueva(0.5, 1.0, 64), Nota::nueva(1.0, 1.5, 62)];
        let red = oye(&[
            (0.5, 1.0, 64, 0.9),
            (0.5, 1.0, 60, 0.9),
            (1.0, 1.5, 62, 0.4),
            (1.0, 1.5, 59, 0.8),
            (1.02, 1.5, 55, 0.8),
        ]);
        let r = juntar(solo, &red, 40);
        assert_eq!(alturas(&r), [60, 64, 55, 59, 62]);
        assert!(r[2].ini == r[4].ini, "las tres parten juntas");
    }

    #[test]
    fn un_bend_no_deja_otra_nota_al_llegar_arriba() {
        let doblada = Nota { bend: 2.0, curva: vec![(0.0, 0.0), (0.4, 2.0)], ..Nota::nueva(0.5, 2.0, 67) };
        let red = oye(&[(0.5, 0.9, 67, 0.9), (0.9, 2.0, 69, 0.6)]);
        let r = juntar(vec![doblada], &red, 40);
        assert_eq!((alturas(&r), r[0].bend), (vec![67], 2.0));
    }

    #[test]
    fn una_repetida_que_el_solo_no_noto_corta_a_la_anterior() {
        let red = oye(&[(0.5, 0.95, 67, 0.9), (1.0, 1.5, 67, 0.9)]);
        let r = juntar(vec![Nota::nueva(0.5, 1.5, 67)], &red, 40);
        assert_eq!(alturas(&r), [67, 67]);
        assert_eq!(r[0].fin, r[1].ini);
    }

    #[test]
    fn el_ruido_de_la_mano_no_es_una_nota() {
        let solo = vec![Nota::nueva(0.5, 1.0, 76), Nota::nueva(1.0, 1.5, 74), Nota::nueva(2.0, 2.5, 76)];
        let mut suena = vec![(0.5, 1.0, 76, 0.9), (1.0, 1.5, 74, 0.9), (2.0, 2.5, 76, 0.9), (1.6, 1.9, 40, 0.7)];
        assert_eq!(alturas(&juntar(solo.clone(), &oye(&suena), 40)), [76, 74, 76]);
        // si parte junto con el solo, la tocó
        suena[3].0 = 1.0;
        assert_eq!(alturas(&juntar(solo, &oye(&suena), 40)), [76, 40, 74, 76]);
    }

    #[test]
    fn lo_que_la_red_no_oye_se_va() {
        let solo = vec![Nota::nueva(0.5, 1.0, 64), Nota::nueva(1.0, 1.1, 52)];
        assert_eq!(alturas(&juntar(solo, &oye(&[(0.5, 1.0, 64, 0.9)]), 40)), [64]);
    }
}
