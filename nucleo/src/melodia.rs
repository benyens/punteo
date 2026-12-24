//! Motor para lo que se sopla o se canta: una nota a la vez, y sin púa.
//!
//! El motor de solos corta las notas donde oye la púa, y un saxo liga frases enteras de un soplido. Acá se
//! elige de una vez el camino más probable por el tramo completo: en cada momento suena una nota o no
//! suena nada, y cambiar tiene un costo que baja donde la red oye un ataque.

use crate::modelos::{Activaciones, CUADROS_POR_SEGUNDO, NOTAS, PRIMERA_NOTA};
use crate::nota::Nota;
use crate::solo::{Cuadro, PASO, fuerza, tiene_vibrato};

/// De Do 2 a Do 7: del saxo barítono al clarinete.
const TECLAS: std::ops::RangeInclusive<usize> = 36 - PRIMERA_NOTA as usize..=96 - PRIMERA_NOTA as usize;
const NOTA_MINIMA: f64 = 0.052;
/// Bajo este ataque, la nota llega ligada de la anterior.
const ATAQUE_CLARO: f64 = 0.3;

/// Cuánto cuesta cada cosa. Ajustado con doce solos reales de saxo, trompeta, trombón y clarinete.
mod peso {
    /// Que la red de notas no oiga la nota.
    pub const NOTA: f64 = 0.69;
    /// Que la altura medida esté lejos de la nota.
    pub const ALTURA: f64 = 1.43;
    /// Semitonos de holgura en esa medida.
    pub const HOLGURA: f64 = 0.38;
    /// Tope de lo anterior, para que un cuadro malo no decida solo.
    pub const TOPE: f64 = 4.8;
    /// Lo que da la red por una tecla que no suena.
    pub const PISO: f64 = 0.036;
    /// Lo que se espera de un cuadro sin nota.
    pub const NADA: f64 = -1.25;
    pub const CAMBIAR: f64 = 6.0;
    pub const CAMBIAR_CON_ATAQUE: f64 = 5.6;
    pub const REPETIR: f64 = 7.1;
    pub const REPETIR_CON_ATAQUE: f64 = 8.1;
    pub const CALLAR: f64 = 5.6;
}

/// Estado que sigue a la última tecla: no suena nada.
const NADA: usize = NOTAS;

pub fn transcribir(cuadros: &[Cuadro], activaciones: &Activaciones, cents: f64) -> Vec<Nota> {
    let altura: Vec<f64> = cuadros.iter().map(|c| c.midi - cents / 100.0).collect();
    let en_red = |i: usize| {
        ((cuadros[i].t * CUADROS_POR_SEGUNDO).round_ties_even() as usize).min(activaciones.nota.len().saturating_sub(1))
    };
    let mut notas = Vec::new();
    let mut desde = 0;
    let camino = mejor_camino(cuadros, &altura, activaciones, en_red);
    for i in 1..=camino.len() {
        if i < camino.len() && camino[i] == (camino[desde].0, false) {
            continue;
        }
        let tecla = camino[desde].0;
        if tecla != NADA && (i - desde) as f64 * PASO >= NOTA_MINIMA {
            let midi = tecla as i32 + PRIMERA_NOTA;
            let mut nota = Nota::nueva(cuadros[desde].t, cuadros[i - 1].t + PASO, midi);
            nota.fuerza = fuerza(&nota, activaciones);
            nota.ligada = notas.last().is_some_and(|previa: &Nota| {
                nota.ini - previa.fin < 0.03
                    && (1..=4).contains(&(midi - previa.midi).abs())
                    && ataque(activaciones, en_red(desde), tecla) < ATAQUE_CLARO
            });
            if nota.dur() > 0.28 {
                let relativa: Vec<f64> = altura[desde..i].iter().map(|m| m - midi as f64).collect();
                nota.vibrato = tiene_vibrato(&relativa[relativa.len() / 3..]);
            }
            notas.push(nota);
        }
        desde = i;
    }
    notas
}

/// En cada cuadro, qué tecla suena y si recién parte.
fn mejor_camino(
    cuadros: &[Cuadro],
    altura: &[f64],
    activaciones: &Activaciones,
    en_red: impl Fn(usize) -> usize,
) -> Vec<(usize, bool)> {
    if cuadros.is_empty() || activaciones.nota.is_empty() {
        return Vec::new();
    }
    // de dónde convino llegar a cada estado, y si ahí parte una nota
    let mut venir_de: Vec<[(u8, bool); NOTAS + 1]> = Vec::with_capacity(cuadros.len());
    let mut hasta_aqui = [0f64; NOTAS + 1];
    for (i, cuadro) in cuadros.iter().enumerate() {
        let q = en_red(i);
        let suena = &activaciones.nota[q];
        let mejor = (0..=NADA).max_by(|a, b| hasta_aqui[*a].total_cmp(&hasta_aqui[*b])).unwrap_or(NADA);
        let mut llegar = [f64::NEG_INFINITY; NOTAS + 1];
        let mut origen = [(0u8, false); NOTAS + 1];
        // cuando a la altura no se le puede creer, todas las notas quedan a medio camino
        let sin_altura = 0.5 * (1.0 - cuadro.confianza) * peso::TOPE;
        for tecla in TECLAS {
            let lejos = altura[i] - (tecla as i32 + PRIMERA_NOTA) as f64;
            let error = (lejos * lejos / (2.0 * peso::HOLGURA * peso::HOLGURA)).min(peso::TOPE);
            let oida = peso::NOTA * (suena[tecla] as f64 + peso::PISO).ln()
                - peso::ALTURA * (cuadro.confianza * error + sin_altura);
            let ataque = ataque(activaciones, q, tecla);
            let sigue = hasta_aqui[tecla];
            let repite = sigue - peso::REPETIR + peso::REPETIR_CON_ATAQUE * ataque;
            let cambia = hasta_aqui[mejor] - peso::CAMBIAR + peso::CAMBIAR_CON_ATAQUE * ataque;
            let (total, de) = if sigue >= repite && sigue >= cambia {
                (sigue, (tecla as u8, false))
            } else if repite >= cambia {
                (repite, (tecla as u8, true))
            } else {
                (cambia, (mejor as u8, true))
            };
            llegar[tecla] = total + oida;
            origen[tecla] = de;
        }
        let la_mas_clara = suena.iter().fold(0f32, |a, b| a.max(*b)) as f64;
        let mut nada = peso::NADA;
        if cuadro.confianza > 0.0 {
            nada += peso::NOTA * (1.02 - la_mas_clara).ln() - 0.5 * peso::ALTURA * cuadro.confianza * peso::TOPE;
        }
        let calla = hasta_aqui[mejor] - peso::CALLAR;
        let sigue = hasta_aqui[NADA];
        (llegar[NADA], origen[NADA]) =
            if sigue >= calla { (sigue + nada, (NADA as u8, false)) } else { (calla + nada, (mejor as u8, false)) };
        hasta_aqui = llegar;
        venir_de.push(origen);
    }
    let mut estado = (0..=NADA).max_by(|a, b| hasta_aqui[*a].total_cmp(&hasta_aqui[*b])).unwrap_or(NADA);
    let mut camino: Vec<(usize, bool)> = Vec::with_capacity(venir_de.len());
    for origen in venir_de.iter().rev() {
        let (previo, parte) = origen[estado];
        camino.push((estado, parte));
        estado = previo as usize;
    }
    camino.reverse();
    camino
}

/// Qué tan claro es que la nota parte en ese cuadro o en los de al lado.
fn ataque(activaciones: &Activaciones, q: usize, tecla: usize) -> f64 {
    let cerca = q.saturating_sub(1)..(q + 2).min(activaciones.ataque.len());
    activaciones.ataque[cerca].iter().fold(0f32, |a, c| a.max(c[tecla])) as f64
}
