//! En qué cuerda y traste tocar cada nota.
//!
//! El audio solo da la altura, y la misma nota sale en hasta cinco lugares del mástil. Se elige el
//! camino completo que menos hace trabajar la mano izquierda, respetando lo que la persona haya fijado.
//!
//! Cuánto cuesta cada cosa no está puesto a ojo: sale de ajustar los pesos a 180 solos de seis guitarristas
//! anotados con cuerda y traste (GuitarSet) y dos solos eléctricos (GOAT). En guitarristas que el ajuste
//! no vio acierta la cuerda exacta en dos de cada tres notas; el resto suele ser otra posición posible.

use crate::nota::Nota;

pub const TRASTES: i32 = 24;
/// Con menos segundos que estos entre una y otra, dos notas son un solo ataque.
pub const JUNTAS: f64 = 0.03;
const MAX_FORMAS: usize = 120;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lugar {
    /// 0 es la más grave.
    pub cuerda: usize,
    pub traste: i32,
}

/// Una manera de tocar un ataque: dónde va cada nota y en qué traste queda el índice.
struct Forma {
    lugares: Vec<Lugar>,
    posicion: i32,
    costo: f64,
}

/// `fijas[i]` obliga a la nota `i` a ir en esa cuerda. Devuelve `None` en las que no caben en el mástil.
pub fn digitar(notas: &[Nota], fijas: &[Option<usize>], cuerdas: &[i32]) -> Vec<Option<Lugar>> {
    let mut resultado = vec![None; notas.len()];
    let mut etapas: Vec<(Vec<usize>, Vec<Forma>)> = Vec::new();
    for mut grupo in simultaneas(notas) {
        grupo.retain(|&i| !lugares(&notas[i], fijas[i], cuerdas).is_empty());
        grupo.truncate(cuerdas.len());
        while !grupo.is_empty() {
            let formas = formas(&grupo, notas, fijas, cuerdas);
            if !formas.is_empty() {
                etapas.push((grupo, formas));
                break;
            }
            // acorde imposible: sobra la nota menos segura
            let debil = (0..grupo.len())
                .min_by(|a, b| notas[grupo[*a]].fuerza.total_cmp(&notas[grupo[*b]].fuerza))
                .expect("el grupo no está vacío");
            grupo.remove(debil);
        }
    }
    let Some((_, primeras)) = etapas.first() else { return resultado };

    // Viterbi: el costo acumulado de llegar a cada forma, y desde cuál convino llegar
    let mut acumulado: Vec<f64> = primeras.iter().map(|f| f.costo).collect();
    let mut venir_de: Vec<Vec<usize>> = Vec::new();
    for par in etapas.windows(2) {
        let ((grupo_a, formas_a), (grupo_b, formas_b)) = (&par[0], &par[1]);
        let cambio = Cambio::entre(grupo_a, grupo_b, notas);
        let (mut costos, mut origenes) = (Vec::new(), Vec::new());
        for b in formas_b {
            let (origen, costo) = formas_a
                .iter()
                .enumerate()
                .map(|(i, a)| (i, acumulado[i] + cambio.costo(a, b)))
                .min_by(|p, q| p.1.total_cmp(&q.1))
                .expect("cada etapa tiene formas");
            costos.push(costo + b.costo);
            origenes.push(origen);
        }
        acumulado = costos;
        venir_de.push(origenes);
    }
    let mut forma = (0..acumulado.len()).min_by(|a, b| acumulado[*a].total_cmp(&acumulado[*b])).unwrap_or(0);
    for (etapa, (grupo, formas)) in etapas.iter().enumerate().rev() {
        for (&i, &lugar) in grupo.iter().zip(&formas[forma].lugares) {
            resultado[i] = Some(lugar);
        }
        if etapa > 0 {
            forma = venir_de[etapa - 1][forma];
        }
    }
    resultado
}

/// Índices de las notas agrupados por ataque, de grave a aguda. `notas` viene en orden de inicio.
pub fn simultaneas(notas: &[Nota]) -> Vec<Vec<usize>> {
    let mut grupos: Vec<Vec<usize>> = Vec::new();
    for (i, n) in notas.iter().enumerate() {
        match grupos.last_mut() {
            Some(g) if n.ini - notas[g[0]].ini < JUNTAS && !n.ligada => g.push(i),
            _ => grupos.push(vec![i]),
        }
    }
    for g in &mut grupos {
        g.sort_by_key(|&i| notas[i].midi);
    }
    grupos
}

/// Dónde se puede tocar una nota y cuánto molesta cada lugar.
fn lugares(nota: &Nota, fija: Option<usize>, cuerdas: &[i32]) -> Vec<(Lugar, f64)> {
    // índice desde la más aguda: se prefieren las del medio, y doblar cuesta más en las graves
    const CUERDA: [f64; 8] = [0.0, 0.05, -0.1, 0.1, 0.3, 0.6, 0.6, 0.6];
    const DOBLAR: [f64; 8] = [0.1, 0.0, 0.0, 0.9, 2.0, 2.5, 3.0, 3.0];
    let en = |cuerda: usize| {
        let traste = nota.midi - cuerdas[cuerda];
        if !(0..=TRASTES).contains(&traste) {
            return None;
        }
        let desde_la_aguda = (cuerdas.len() - 1 - cuerda).min(7);
        let mut costo = CUERDA[desde_la_aguda] + 0.5 * (traste - 16).max(0) as f64;
        // la mano descansa cerca del sexto traste; bajar de ahí cuesta más que subir
        costo += if traste < 6 { 0.05 * (6 - traste) as f64 } else { 0.02 * (traste - 6) as f64 };
        if traste == 0 {
            costo += 2.0;
        }
        if nota.bend > 0.0 {
            if traste == 0 {
                return None;
            }
            costo += DOBLAR[desde_la_aguda] + 0.35 * (5 - traste).max(0) as f64;
        }
        Some((Lugar { cuerda, traste }, costo))
    };
    match fija {
        Some(cuerda) if cuerda < cuerdas.len() => en(cuerda).into_iter().collect(),
        _ => (0..cuerdas.len()).filter_map(en).collect(),
    }
}

fn formas(grupo: &[usize], notas: &[Nota], fijas: &[Option<usize>], cuerdas: &[i32]) -> Vec<Forma> {
    let mut combinaciones: Vec<(Vec<Lugar>, f64)> = vec![(Vec::new(), 0.0)];
    for &i in grupo {
        let opciones = lugares(&notas[i], fijas[i], cuerdas);
        combinaciones = combinaciones
            .iter()
            .flat_map(|(puestas, costo)| {
                opciones.iter().filter(|(l, _)| puestas.iter().all(|p| p.cuerda != l.cuerda)).map(move |(l, c)| {
                    let mut todas = puestas.clone();
                    todas.push(*l);
                    (todas, costo + c)
                })
            })
            .collect();
    }
    let con_bend = grupo.iter().any(|&i| notas[i].bend > 0.0);
    let mut resultado = Vec::new();
    for (puestas, suma) in combinaciones {
        let pisados = || puestas.iter().map(|l| l.traste).filter(|t| *t > 0);
        let (menor, mayor) = (pisados().min().unwrap_or(0), pisados().max().unwrap_or(0));
        let mut costo = suma / puestas.len() as f64;
        if puestas.len() > 1 {
            if mayor - menor > 5 {
                continue;
            }
            let de = |f: fn(usize, usize) -> usize| puestas.iter().map(|l| l.cuerda).reduce(f).unwrap_or(0);
            let saltadas = de(usize::max) - de(usize::min) + 1 - puestas.len();
            let cruzadas = puestas.windows(2).any(|p| p[0].cuerda > p[1].cuerda);
            costo += 0.4 * (mayor - menor) as f64 + 0.25 * saltadas as f64 + if cruzadas { 0.5 } else { 0.0 };
        }
        if mayor == 0 {
            // al aire, la mano sigue donde estaba
            resultado.extend((1..20).map(|posicion| Forma {
                lugares: puestas.clone(),
                posicion,
                costo: costo + 0.05 * posicion as f64,
            }));
            continue;
        }
        for posicion in (mayor - 4).max(1)..=menor {
            let doblar_con_el_indice = if con_bend && mayor == posicion { 0.5 } else { 0.0 };
            resultado.push(Forma { lugares: puestas.clone(), posicion, costo: costo + doblar_con_el_indice });
        }
    }
    resultado.sort_by(|a, b| a.costo.total_cmp(&b.costo));
    resultado.truncate(MAX_FORMAS);
    resultado
}

/// Lo que cuesta pasar de un ataque al siguiente.
struct Cambio {
    /// Sube mientras menos tiempo haya para mover la mano.
    apuro: f64,
    entre_sueltas: bool,
    /// Lo que cuesta cambiar de cuerda si suenan unidas. Un slide no se puede; un ligado es una sospecha.
    despegar: f64,
    misma_altura: bool,
}

impl Cambio {
    fn entre(a: &[usize], b: &[usize], notas: &[Nota]) -> Self {
        let (primera, segunda) = (&notas[a[0]], &notas[b[0]]);
        let silencio = segunda.ini - a.iter().map(|&i| notas[i].fin).fold(f64::MIN, f64::max);
        let entre_sueltas = a.len() == 1 && b.len() == 1;
        Self {
            apuro: if silencio < 0.4 { 1.0 / (0.18 + (segunda.ini - primera.ini).min(1.5)) } else { 1.0 },
            entre_sueltas,
            despegar: match entre_sueltas {
                true if segunda.slide => 3.0,
                true if segunda.ligada => 0.8,
                _ => 0.0,
            },
            misma_altura: primera.midi == segunda.midi,
        }
    }

    fn costo(&self, a: &Forma, b: &Forma) -> f64 {
        let mut costo = 0.56 * (a.posicion - b.posicion).abs() as f64 * self.apuro;
        let entre_cuerdas =
            a.lugares.iter().flat_map(|p| b.lugares.iter().map(|q| p.cuerda.abs_diff(q.cuerda))).min().unwrap_or(0);
        costo += 0.25 * entre_cuerdas as f64;
        let (p, q) = (a.lugares[0], b.lugares[0]);
        if p.cuerda != q.cuerda {
            costo += self.despegar;
        }
        if self.entre_sueltas && self.misma_altura && p != q {
            costo += 2.0;
        }
        costo
    }
}
