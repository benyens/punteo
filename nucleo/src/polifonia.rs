//! Varias notas a la vez, leídas de las activaciones de la red.

use crate::modelos::{Activaciones, CUADROS_POR_SEGUNDO, NOTAS, PRIMERA_NOTA};
use crate::nota::Nota;

const NOTA_PRESENTE: f32 = 0.3;
const NOTA_MINIMA: f64 = 0.07;
/// Cuadros seguidos sin señal que hacen falta para dar la nota por terminada.
const PACIENCIA: usize = 11;
const MAS_AGUDA: i32 = 88;

/// Todas las notas que la red cree oír entre `mas_grave` y Mi 6. Mismo criterio que el decodificador
/// original de Basic Pitch.
pub fn notas(activaciones: &Activaciones, mas_grave: i32, umbral_ataque: f32) -> Vec<Nota> {
    let cuadros = activaciones.nota.len();
    if cuadros < 4 {
        return Vec::new();
    }
    let teclas = (mas_grave - PRIMERA_NOTA).max(0) as usize..=(MAS_AGUDA - PRIMERA_NOTA) as usize;
    let recortar = |origen: &[[f32; NOTAS]]| -> Vec<[f32; NOTAS]> {
        origen.iter().map(|c| std::array::from_fn(|k| if teclas.contains(&k) { c[k] } else { 0.0 })).collect()
    };
    let (mut suena, mut ataque) = (recortar(&activaciones.nota), recortar(&activaciones.ataque));

    // un salto brusco de la activación también es un ataque, aunque la red no lo marque
    let salto = |q: usize, k: usize| {
        (suena[q][k] - suena[q.saturating_sub(1)][k]).min(suena[q][k] - suena[q.saturating_sub(2)][k]).max(0.0)
    };
    let saltos: Vec<[f32; NOTAS]> = (0..cuadros).map(|q| std::array::from_fn(|k| salto(q, k))).collect();
    let maximo = |m: &[[f32; NOTAS]]| m.iter().flatten().fold(0f32, |a, b| a.max(*b));
    let (mayor_salto, mayor_ataque) = (maximo(&saltos), maximo(&ataque));
    if mayor_salto > 0.0 {
        for (a, s) in ataque.iter_mut().flatten().zip(saltos.iter().flatten()) {
            *a = a.max(mayor_ataque * s / mayor_salto);
        }
    }

    let mut halladas = Vec::new();
    for inicio in (1..cuadros - 1).rev() {
        for tecla in teclas.clone() {
            let v = ataque[inicio][tecla];
            if v < umbral_ataque || v <= ataque[inicio - 1][tecla] || v <= ataque[inicio + 1][tecla] {
                continue;
            }
            let (mut fin, mut sin_senal) = (inicio + 1, 0);
            while fin < cuadros - 1 && sin_senal < PACIENCIA {
                sin_senal = if suena[fin][tecla] < NOTA_PRESENTE { sin_senal + 1 } else { 0 };
                fin += 1;
            }
            fin -= sin_senal;
            if fin <= inicio + (NOTA_MINIMA * CUADROS_POR_SEGUNDO) as usize {
                continue;
            }
            let suma: f32 = activaciones.nota[inicio..fin].iter().map(|c| c[tecla]).sum();
            for cuadro in &mut suena[inicio..fin] {
                cuadro[tecla.saturating_sub(1)..(tecla + 2).min(NOTAS)].fill(0.0);
            }
            let mut nota = Nota::nueva(
                inicio as f64 / CUADROS_POR_SEGUNDO,
                fin as f64 / CUADROS_POR_SEGUNDO,
                tecla as i32 + PRIMERA_NOTA,
            );
            nota.fuerza = (suma / (fin - inicio) as f32) as f64;
            halladas.push(nota);
        }
    }
    halladas.sort_by(|a, b| a.ini.total_cmp(&b.ini).then(a.midi.cmp(&b.midi)));
    // la distorsión inventa armónicos, pero una octava tocada de verdad casi nunca suena tanto más débil
    sin_armonicos(halladas, 0.72)
}

/// Lo que toca un piano. Sus cuerdas largas dan octavas tan fuertes que la red las cree notas.
pub fn piano(activaciones: &Activaciones, mas_grave: i32) -> Vec<Nota> {
    sin_armonicos(notas(activaciones, mas_grave, 0.5), 1.0)
}

/// Saca las que calzan con un armónico de otra más grave del mismo ataque y no llegan a esa parte de su fuerza.
fn sin_armonicos(notas: Vec<Nota>, parte: f64) -> Vec<Nota> {
    const ARMONICOS: [i32; 6] = [12, 19, 24, 28, 31, 36];
    let es_armonico = |i: usize| {
        let alta = &notas[i];
        notas[i.saturating_sub(8)..(i + 9).min(notas.len())].iter().any(|baja| {
            (alta.ini - baja.ini).abs() < 0.05
                && ARMONICOS.contains(&(alta.midi - baja.midi))
                && alta.fuerza < parte * baja.fuerza
        })
    };
    let quedan: Vec<bool> = (0..notas.len()).map(|i| !es_armonico(i)).collect();
    notas.into_iter().zip(quedan).filter(|(_, queda)| *queda).map(|(n, _)| n).collect()
}
