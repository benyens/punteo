//! Deducir la afinación.
//!
//! Los cents de la grabación se miden directo. En qué nota está cada cuerda no se puede medir: se
//! deduce de la nota más grave que se repite, de lo cómodos que quedan los acordes y del bajo.

use std::collections::{BTreeSet, HashMap};

use anyhow::{bail, ensure};
use serde::{Deserialize, Serialize};

use crate::modelos::{self, Activaciones, CUADROS_POR_SEGUNDO, PRIMERA_NOTA};
use crate::nota::{Nota, nombre, nombre_con_octava};
use crate::senal::{mediana, percentil, remuestrear};

/// Bajo este La hay que preguntarse si lo que suena es la guitarra.
const GRAVE: i32 = 45;
/// Y bajo este Re, suele ser el bajo colado en la pista. Quien baja tanto la guitarra usa mucho esa cuerda.
const MUY_GRAVE: i32 = 38;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Confianza {
    Alta,
    Media,
    Baja,
    /// La eligió la persona.
    Manual,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Afinacion {
    pub clave: String,
    pub nombre: String,
    /// Altura MIDI de cada cuerda al aire, de la más grave a la más aguda.
    pub cuerdas: Vec<i32>,
    pub confianza: Confianza,
    /// Por qué se eligió, en palabras.
    pub motivo: String,
}

struct Conocida {
    clave: &'static str,
    nombre: &'static str,
    cuerdas: &'static [i32],
    /// Qué tan rara es; desempata entre las que calzan igual.
    rareza: f64,
}

const fn conocida(clave: &'static str, nombre: &'static str, cuerdas: &'static [i32], rareza: f64) -> Conocida {
    Conocida { clave, nombre, cuerdas, rareza }
}

static CONOCIDAS: [Conocida; 20] = [
    conocida("estandar", "Estándar (E A D G B E)", &[40, 45, 50, 55, 59, 64], 0.0),
    conocida("eb", "Medio tono abajo (Eb Ab Db Gb Bb Eb)", &[39, 44, 49, 54, 58, 63], 1.1),
    conocida("d", "Un tono abajo (D G C F A D)", &[38, 43, 48, 53, 57, 62], 1.8),
    conocida("c#", "Tono y medio abajo (C# F# B E G# C#)", &[37, 42, 47, 52, 56, 61], 2.6),
    conocida("c", "Dos tonos abajo (C F Bb Eb G C)", &[36, 41, 46, 51, 55, 60], 2.6),
    conocida("b", "Dos tonos y medio abajo (B E A D F# B)", &[35, 40, 45, 50, 54, 59], 3.0),
    conocida("drop-d", "Drop D (D A D G B E)", &[38, 45, 50, 55, 59, 64], 1.0),
    conocida("drop-c#", "Drop C# (C# G# C# F# A# D#)", &[37, 44, 49, 54, 58, 63], 1.9),
    conocida("drop-c", "Drop C (C G C F A D)", &[36, 43, 48, 53, 57, 62], 1.9),
    conocida("drop-b", "Drop B (B F# B E G# C#)", &[35, 42, 47, 52, 56, 61], 2.5),
    conocida("drop-a#", "Drop A# (A# F A# D# G C)", &[34, 41, 46, 51, 55, 60], 3.0),
    conocida("7-cuerdas", "7 cuerdas (B E A D G B E)", &[35, 40, 45, 50, 55, 59, 64], 2.4),
    conocida("7-drop-a", "7 cuerdas drop A (A E A D G B E)", &[33, 40, 45, 50, 55, 59, 64], 3.2),
    conocida("7-bb", "7 cuerdas medio tono abajo (Bb Eb Ab Db Gb Bb Eb)", &[34, 39, 44, 49, 54, 58, 63], 3.4),
    conocida("8-cuerdas", "8 cuerdas (F# B E A D G B E)", &[30, 35, 40, 45, 50, 55, 59, 64], 3.6),
    conocida("8-drop-e", "8 cuerdas drop E (E B E A D G B E)", &[28, 35, 40, 45, 50, 55, 59, 64], 3.8),
    conocida("8-f", "8 cuerdas medio tono abajo (F Bb Eb Ab Db Gb Bb Eb)", &[29, 34, 39, 44, 49, 54, 58, 63], 3.8),
    conocida("dadgad", "DADGAD", &[38, 45, 50, 55, 57, 62], 3.4),
    conocida("sol-abierto", "Sol abierto (D G D G B D)", &[38, 43, 50, 55, 59, 62], 3.4),
    conocida("re-abierto", "Re abierto (D A D F# A D)", &[38, 45, 50, 54, 57, 62], 3.6),
];

impl Conocida {
    fn como(&self, confianza: Confianza, motivo: String) -> Afinacion {
        Afinacion {
            clave: self.clave.into(),
            nombre: self.nombre.into(),
            cuerdas: self.cuerdas.to_vec(),
            confianza,
            motivo,
        }
    }
}

/// Las afinaciones que se pueden elegir a mano: (clave, nombre).
pub fn conocidas() -> Vec<(&'static str, &'static str)> {
    CONOCIDAS.iter().map(|c| (c.clave, c.nombre)).collect()
}

pub fn por_clave(clave: &str) -> Option<Afinacion> {
    if let Some(alturas) = clave.strip_prefix(A_MANO) {
        return a_mano(alturas.split(',').map(|a| a.parse().ok()).collect::<Option<_>>()?).ok();
    }
    CONOCIDAS.iter().find(|c| c.clave == clave).map(|c| c.como(Confianza::Manual, String::new()))
}

/// La clave de una afinación escrita a mano son sus alturas, así que se entiende en cualquier computador.
const A_MANO: &str = "a-mano:";

/// Lee una afinación escrita de la cuerda más grave a la más aguda: "EADGBE", "E A E A D F#" o "E1 A1 E2 A2 D3 F#3".
///
/// Sin octavas, cada cuerda es la primera más aguda que la anterior, y la más grave queda donde suele estar en una
/// guitarra con ese número de cuerdas. `octavas` la corre entera.
pub fn escrita(texto: &str, octavas: i32) -> anyhow::Result<Afinacion> {
    let leidas = leer(texto)?;
    ensure!((4..=8).contains(&leidas.len()), "Van entre 4 y 8 cuerdas, y ahí hay {}.", leidas.len());
    let piso = match leidas.len() {
        8 => 24,
        7 => 29,
        _ => 33,
    };
    let mut cuerdas: Vec<i32> = Vec::new();
    for (nota, octava) in leidas {
        let desde = cuerdas.last().map_or(piso, |previa| previa + 1);
        cuerdas.push(octava.map_or(desde + (nota - desde).rem_euclid(12), |o| nota + 12 * (o + 1)));
    }
    cuerdas.iter_mut().for_each(|c| *c += 12 * octavas);
    a_mano(cuerdas)
}

/// Las notas de un texto, de Do (0) a Si (11), con su octava si la trae.
fn leer(texto: &str) -> anyhow::Result<Vec<(i32, Option<i32>)>> {
    let sueltas = texto.split(|c: char| c.is_whitespace() || ",-".contains(c)).filter(|p| !p.is_empty()).count() > 1;
    let mut letras = texto.chars().peekable();
    let mut notas = Vec::new();
    while let Some(letra) = letras.next() {
        if letra.is_whitespace() || ",-".contains(letra) {
            continue;
        }
        let Some(mut nota) = "C D EF G A B".find(letra.to_ascii_uppercase()) else {
            bail!("No entiendo «{letra}». Usa letras de la A a la G, con # o b.");
        };
        // en "eadgbe" la b es un Si, y en "Eb Ab Db" es un bemol
        let puede_ser_bemol = sueltas || letra.is_uppercase();
        if letras.next_if(|c| "#♯".contains(*c)).is_some() {
            nota += 1;
        } else if letras.next_if(|c| *c == '♭' || (*c == 'b' && puede_ser_bemol)).is_some() {
            nota += 11;
        }
        let octava = letras.next_if(char::is_ascii_digit).and_then(|c| c.to_digit(10));
        notas.push((nota as i32 % 12, octava.map(|o| o as i32)));
    }
    Ok(notas)
}

fn a_mano(cuerdas: Vec<i32>) -> anyhow::Result<Afinacion> {
    ensure!(cuerdas.is_sorted_by(|a, b| a < b), "Las cuerdas van de la más grave a la más aguda.");
    let caben = cuerdas.first().is_some_and(|c| *c >= PRIMERA_NOTA) && cuerdas.last().is_some_and(|c| *c <= 76);
    ensure!(caben, "Ninguna guitarra llega a esas alturas.");
    if let Some(conocida) = CONOCIDAS.iter().find(|c| c.cuerdas == cuerdas) {
        return Ok(conocida.como(Confianza::Manual, String::new()));
    }
    let nombres: Vec<String> = cuerdas.iter().map(|c| nombre_con_octava(*c)).collect();
    let alturas: Vec<String> = cuerdas.iter().map(i32::to_string).collect();
    Ok(Afinacion {
        clave: format!("{A_MANO}{}", alturas.join(",")),
        nombre: format!("A mano ({})", nombres.join(" ")),
        cuerdas,
        confianza: Confianza::Manual,
        motivo: String::new(),
    })
}

/// La línea del bajo: en qué altura MIDI está en cada momento.
pub struct Bajo {
    cuadros: Vec<(f64, f64)>,
}

impl Bajo {
    /// Se le entrega al detector al doble de velocidad, para que un Mi de 41 Hz caiga en su rango.
    pub fn de(x: &[f32], sr: u32, cents: f64) -> Self {
        let r = modelos::altura(&remuestrear(x, sr, 8000));
        let piso = percentil(&r.db, 95.0) - 30.0;
        let cuadros = (0..r.t.len())
            .filter(|&k| r.confianza[k] > 0.6 && r.db[k] > piso)
            .map(|k| (r.t[k] * 2.0, 69.0 + 12.0 * (r.hz[k] / 2.0 / 440.0).log2() - cents / 100.0))
            .collect();
        Self { cuadros }
    }

    fn mas_grave(&self) -> Option<i32> {
        if self.cuadros.len() < 60 {
            return None;
        }
        let mut veces: HashMap<i32, usize> = HashMap::new();
        for (_, m) in &self.cuadros {
            *veces.entry(m.round_ties_even() as i32).or_default() += 1;
        }
        let minimo = (0.015 * self.cuadros.len() as f64).max(12.0);
        veces.into_iter().filter(|(_, n)| *n as f64 >= minimo).map(|(m, _)| m).min()
    }

    fn toca_lo_mismo(&self, nota: &Nota) -> bool {
        let hasta = nota.fin.max(nota.ini + 0.05);
        let durante: Vec<f64> =
            self.cuadros.iter().filter(|(t, _)| *t >= nota.ini && *t <= hasta).map(|(_, m)| *m).collect();
        let iguales = durante.iter().filter(|m| (*m - nota.midi as f64).abs() < 0.6).count();
        iguales * 2 > durante.len()
    }
}

/// Deduce la afinación de todo lo que suena en la pista de guitarra.
pub fn deducir(oidas: &[Nota], activaciones: &Activaciones, bajo: &Bajo) -> Afinacion {
    let graves = graves_de_la_guitarra(oidas, activaciones);
    let es_de_la_guitarra = |n: &Nota| n.midi >= GRAVE || (graves.contains(&n.midi) && !bajo.toca_lo_mismo(n));
    let notas: Vec<&Nota> =
        oidas.iter().filter(|n| es_de_la_guitarra(n) && n.fuerza >= 0.35 && n.dur() >= 0.06).collect();
    if notas.len() < 8 {
        return CONOCIDAS[0].como(Confianza::Baja, "hay muy pocas notas para deducirla".into());
    }
    let mut presencia: HashMap<i32, (f64, usize)> = HashMap::new();
    for n in &notas {
        let p = presencia.entry(n.midi).or_default();
        p.0 += n.dur().min(0.5) * n.fuerza;
        p.1 += 1;
    }
    let total: f64 = presencia.values().map(|p| p.0).sum();
    // una sola aparición puede ser un error: la más grave tiene que repetirse
    let minimo = (0.025 * notas.len() as f64).max(3.0);
    let graves: Vec<i32> = presencia
        .iter()
        .filter(|(m, (peso, veces))| (28..65).contains(*m) && *veces as f64 >= minimo && *peso > 0.012 * total)
        .map(|(m, _)| *m)
        .collect();
    let mas_grave = graves
        .iter()
        .copied()
        .min()
        .unwrap_or_else(|| percentil(&notas.iter().map(|n| n.midi as f64).collect::<Vec<_>>(), 2.0) as i32);
    let acordes = acordes_frecuentes(&notas);
    let veces: usize = acordes.iter().map(|(_, v)| v).sum();
    let nota_del_bajo = bajo.mas_grave();

    let costo = |c: &Conocida| {
        let sexta = c.cuerdas[0];
        // sin oír la cuerda más grave al aire, que los acordes queden cómodos no basta para creer en una rara
        let mut costo = if graves.contains(&sexta) { c.rareza } else { 2.5 * c.rareza };
        let imposibles: f64 = graves.iter().filter(|m| **m < sexta).map(|m| presencia[m].0).sum();
        costo += (160.0 * imposibles / total).min(12.0);
        if mas_grave < sexta {
            costo += 3.0 + 1.5 * (sexta - mas_grave) as f64;
        }
        // si la cuerda más grave está bajo todo lo que suena, no hay razón para creer que está ahí
        costo += 0.9 * (mas_grave - sexta).clamp(0, 6) as f64;
        // y si está, al aire suele ser de lo más tocado
        costo -= 3.0 * (presencia.get(&sexta).map_or(0.0, |p| p.0) / total / 0.12).min(1.0);
        if veces > 0 {
            let incomodidad: f64 =
                acordes.iter().map(|(a, v)| incomodidad(a, c.cuerdas) * *v as f64).sum::<f64>() / veces as f64;
            costo += 1.6 * incomodidad.min(6.0) * (veces as f64 / 12.0).min(1.0);
        }
        // el bajo casi siempre baja junto con la guitarra
        match nota_del_bajo.map(|b| b + 12 - sexta) {
            Some(0) => costo -= 1.0,
            Some(2) if c.clave.contains("drop") => costo -= 0.6,
            _ => {}
        }
        costo
    };
    let mut orden: Vec<(f64, &Conocida)> = CONOCIDAS.iter().map(|c| (costo(c), c)).collect();
    orden.sort_by(|a, b| a.0.total_cmp(&b.0));
    let ((primera, elegida), (segunda, otra)) = (orden[0], orden[1]);
    let (ventaja, sexta, numero) = (segunda - primera, elegida.cuerdas[0], elegida.cuerdas.len());
    let al_aire = mas_grave == sexta;
    let confianza = match (al_aire, ventaja > 1.6) {
        (true, true) => Confianza::Alta,
        (true, false) => Confianza::Media,
        (false, true) if mas_grave - sexta <= 2 => Confianza::Media,
        _ => Confianza::Baja,
    };
    let oida = nombre_con_octava(mas_grave);
    let mut motivo = if al_aire {
        format!("la nota más grave que se repite es {oida}, justo la {numero}ª al aire")
    } else {
        format!("lo más grave que suena es {oida}, no se llega a oír la {numero}ª al aire ({})", nombre(sexta))
    };
    if confianza != Confianza::Alta {
        motivo += &format!("; también podría ser {}", otra.nombre);
    }
    elegida.como(confianza, motivo)
}

/// Las alturas graves que son de la guitarra. Se juzga la altura completa, con todas las veces que
/// suena, porque una sola de más o de menos cambia la respuesta.
///
/// Lo que se cuela es el zumbido que hace una quinta con distorsión, una octava bajo su raíz: ataca con
/// menos claridad, la red duda más de él, y su octava suena tanto o más. Los límites salen de mirar unas
/// 90 alturas graves de guitarras reales y sintéticas, verdaderas y falsas.
fn graves_de_la_guitarra(oidas: &[Nota], activaciones: &Activaciones) -> Vec<i32> {
    let presentes: BTreeSet<i32> = oidas.iter().map(|n| n.midi).filter(|m| *m < GRAVE).collect();
    let la_mas_tocada = presentes.iter().map(|m| oidas.iter().filter(|n| n.midi == *m).count()).max().unwrap_or(0);
    presentes
        .into_iter()
        .filter(|&midi| {
            let tecla = (midi - PRIMERA_NOTA) as usize;
            let fin = activaciones.nota.len();
            let (mut ataques, mut fuerzas, mut octavas) = (Vec::new(), Vec::new(), Vec::new());
            for n in oidas.iter().filter(|n| n.midi == midi) {
                let (a, b) = ((n.ini * CUADROS_POR_SEGUNDO) as usize, (n.fin * CUADROS_POR_SEGUNDO) as usize + 1);
                let cerca = &activaciones.ataque[a.saturating_sub(3).min(fin)..(a + 4).min(fin)];
                let suena = &activaciones.nota[a.min(fin)..b.min(fin)];
                let suma = |k: usize| suena.iter().map(|c| c[k] as f64).sum::<f64>();
                ataques.push(cerca.iter().fold(0f32, |m, c| m.max(c[tecla])) as f64);
                fuerzas.push(n.fuerza);
                octavas.push(suma(tecla + 12) / (suma(tecla) + 1e-6));
            }
            (midi >= MUY_GRAVE || 3 * ataques.len() >= la_mas_tocada)
                && percentil(&ataques, 80.0) >= 0.62
                && mediana(&fuerzas) >= 0.38
                && mediana(&octavas) < 1.25
        })
        .collect()
}

/// Los grupos de notas simultáneas que más se repiten.
fn acordes_frecuentes(notas: &[&Nota]) -> Vec<(Vec<i32>, usize)> {
    let mut grupos: Vec<Vec<&Nota>> = Vec::new();
    for n in notas {
        match grupos.last_mut() {
            Some(g) if n.ini - g[0].ini < 0.045 => g.push(n),
            _ => grupos.push(vec![n]),
        }
    }
    let mut veces: HashMap<Vec<i32>, usize> = HashMap::new();
    for g in grupos {
        let mut alturas: Vec<i32> = g.iter().map(|n| n.midi).collect();
        alturas.sort_unstable();
        alturas.dedup();
        alturas.truncate(6);
        if alturas.len() >= 2 {
            *veces.entry(alturas).or_default() += 1;
        }
    }
    let mut orden: Vec<_> = veces.into_iter().collect();
    orden.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    orden.truncate(40);
    orden
}

/// Qué tan incómoda es la mejor forma de tocar estas alturas, de 0 a 9.
fn incomodidad(alturas: &[i32], cuerdas: &[i32]) -> f64 {
    fn probar(alturas: &[i32], cuerdas: &[i32], desde: usize, trastes: &mut Vec<i32>, mejor: &mut f64) {
        let Some((&altura, resto)) = alturas.split_first() else {
            let pisados: Vec<i32> = trastes.iter().copied().filter(|t| *t > 0).collect();
            let mayor = pisados.iter().max().copied().unwrap_or(0);
            let ancho = mayor - pisados.iter().min().copied().unwrap_or(0);
            let dedos = if ancho == 0 { pisados.len().min(1) } else { pisados.len() }; // todo en un traste es cejilla
            let estirar = if ancho <= 3 { 0.5 * ancho as f64 } else { 3.0 + ancho as f64 };
            *mejor = mejor.min(0.45 * dedos.saturating_sub(1) as f64 + estirar + 0.03 * mayor as f64);
            return;
        };
        for s in desde..cuerdas.len() {
            let traste = altura - cuerdas[s];
            if (0..=22).contains(&traste) {
                trastes.push(traste);
                probar(resto, cuerdas, s + 1, trastes, mejor);
                trastes.pop();
            }
        }
    }
    let mut mejor = 9.0;
    probar(alturas, cuerdas, 0, &mut Vec::new(), &mut mejor);
    mejor
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn entiende_una_afinacion_escrita_de_varias_formas() {
        let cuerdas = |texto, octavas| escrita(texto, octavas).unwrap().cuerdas;
        assert_eq!(escrita("eadgbe", 0).unwrap().clave, "estandar");
        assert_eq!(cuerdas("Eb Ab Db Gb Bb Eb", 0), [39, 44, 49, 54, 58, 63]);
        assert_eq!(cuerdas("eb ab db gb bb eb", 0), [39, 44, 49, 54, 58, 63]);
        assert_eq!(cuerdas("F#BEADGBE", 0), [30, 35, 40, 45, 50, 55, 59, 64]);
        // la de un barítono, que va una octava más abajo de donde se supone
        let baritono = escrita("EAEADF#", -1).unwrap();
        assert_eq!(baritono.cuerdas, [28, 33, 40, 45, 50, 54]);
        assert_eq!(baritono.nombre, "A mano (E1 A1 E2 A2 D3 F#3)");
        assert_eq!(cuerdas("E1 A1 E2 A2 D3 F#3", 0), baritono.cuerdas);
        assert_eq!(por_clave(&baritono.clave), Some(baritono));
    }

    #[test]
    fn dice_que_tiene_de_malo() {
        let error = |texto| escrita(texto, 0).unwrap_err().to_string();
        assert!(error("EAHGBE").contains("«H»"));
        assert!(error("EAD").contains("hay 3"));
        assert!(error("E2 A1 D3 G3").contains("más grave a la más aguda"));
        assert!(por_clave("a-mano:40,x").is_none() && por_clave("a-mano:").is_none());
    }
}
