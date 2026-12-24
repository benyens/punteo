//! Lo que cabe en el mástil: las posiciones de una escala, y la melodía de otro instrumento.

use serde::{Deserialize, Serialize};

use crate::armonia::Escala;
use crate::nota::Nota;

/// Los trastes que alcanza la mano sin moverse, con un estirón del índice hacia atrás.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Posicion {
    pub desde: i32,
    pub hasta: i32,
}

/// Una por cada nota de la pentatónica en la primera cuerda, que es como se aprenden las cajas. La primera
/// cuerda y no la sexta, porque bajar la sexta (drop D) no mueve las demás.
pub fn posiciones(escala: &Escala, cuerdas: &[i32]) -> Vec<Posicion> {
    let primera = cuerdas[cuerdas.len() - 1];
    (0..=17)
        .filter(|traste| escala.es_pentatonica(primera + traste))
        .map(|traste| Posicion { desde: (traste - 1).max(0), hasta: traste + 3 })
        .collect()
}

/// Lleva una melodía pensada para otro instrumento al rango de la guitarra. La mueve entera, de a octavas, solo si
/// vale la pena; las pocas notas que queden fuera se doblan solas. Devuelve cuántas octavas la movió.
pub fn acomodar(mut notas: Vec<Nota>, cuerdas: &[i32]) -> (Vec<Nota>, i32) {
    const TRASTES: i32 = 22;
    let (grave, aguda) = (cuerdas[0], cuerdas[cuerdas.len() - 1]);
    let molestia = |midi: i32| match midi {
        m if m < grave || m > aguda + TRASTES => 1.0,
        // tan arriba se toca, pero cuesta
        m if m > aguda + 17 => 0.3,
        _ => 0.0,
    };
    let costo = |octavas: i32| {
        let total: f64 = notas.iter().map(|n| molestia(n.midi + 12 * octavas)).sum();
        total + 0.2 * notas.len() as f64 * octavas.abs() as f64
    };
    let octavas = [0, -1, 1, -2, 2].into_iter().min_by(|a, b| costo(*a).total_cmp(&costo(*b))).unwrap_or(0);
    for nota in &mut notas {
        nota.midi += 12 * octavas;
        while nota.midi < grave {
            nota.midi += 12;
        }
        while nota.midi > aguda + TRASTES {
            nota.midi -= 12;
        }
    }
    (notas, octavas)
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::armonia::Modo;

    #[test]
    fn un_clarinete_agudo_baja_una_octava_y_un_saxo_se_queda() {
        let estandar = [40, 45, 50, 55, 59, 64];
        let alturas = |midis: &[i32]| -> (Vec<i32>, i32) {
            let (notas, octavas) = acomodar(midis.iter().map(|m| Nota::nueva(0.0, 1.0, *m)).collect(), &estandar);
            (notas.iter().map(|n| n.midi).collect(), octavas)
        };
        assert_eq!(alturas(&[88, 91, 86, 90]), (vec![76, 79, 74, 78], -1));
        assert_eq!(alturas(&[44, 60, 75]), (vec![44, 60, 75], 0));
        // una sola nota fuera no mueve el resto
        assert_eq!(alturas(&[60, 62, 64, 65, 67, 38]), (vec![60, 62, 64, 65, 67, 50], 0));
    }

    #[test]
    fn la_menor_tiene_su_caja_en_el_quinto_traste() {
        let escala = Escala { tonica: 9, modo: Modo::Menor };
        let estandar = [40, 45, 50, 55, 59, 64];
        let cajas = posiciones(&escala, &estandar);
        assert!(cajas.contains(&Posicion { desde: 4, hasta: 8 }));
        // cada cuerda tiene dentro al menos dos notas de la pentatónica
        for caja in cajas {
            for cuerda in estandar {
                let hay = (caja.desde..=caja.hasta).filter(|t| escala.es_pentatonica(cuerda + t)).count();
                assert!(hay >= 2, "{caja:?} en la cuerda {cuerda}");
            }
        }
    }
}
