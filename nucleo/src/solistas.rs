//! Quién lleva la melodía en cada parte de la canción.

use crate::senal::{mediana, percentil, rms};
use crate::solo::Curva;
use crate::{Instrumento, Parte, Pistas, SR, Tramo};

/// Un instrumento que suena en la canción.
pub struct Suena {
    pub instrumento: Instrumento,
    pub curva: Curva,
    /// Su volumen en cada segundo.
    volumen: Vec<f64>,
}

/// `volumen`: el de la mezcla.
pub fn que_suenan(pistas: &Pistas, volumen: f64) -> Vec<Suena> {
    /// 26 dB bajo la mezcla ya es lo que se cuela al separar.
    const COLADO: f64 = 0.05;
    const SEGUNDOS: usize = 5;
    let piso = (COLADO * volumen).max(1e-3);
    Instrumento::TODOS
        .into_iter()
        .filter_map(|instrumento| {
            let x = pistas.de(instrumento);
            let volumen: Vec<f64> = x.chunks(SR as usize).map(rms).collect();
            let suena = volumen.iter().filter(|v| **v > piso).count();
            // el registro grave de cada uno: una guitarra de ocho cuerdas, un saxo barítono
            let mas_grave = if instrumento == Instrumento::Guitarra { 32 } else { 36 };
            (suena >= SEGUNDOS.min(volumen.len() / 2).max(1)).then(|| Suena {
                instrumento,
                curva: Curva::de(x, SR, mas_grave),
                volumen,
            })
        })
        .collect()
}

impl Suena {
    /// Si en ese segundo se le oye una altura clara, sobre `piso`, casi la mitad del tiempo.
    fn con_altura(&self, segundo: usize, piso: f64) -> bool {
        let cuadro = |t: usize| self.curva.t.partition_point(|x| *x < t as f64);
        let parte = &self.curva.midi[cuadro(segundo)..cuadro(segundo + 1)];
        parte.iter().filter(|m| **m > piso).count() as f64 > 0.45 * parte.len() as f64
    }

    fn contorno(&self) -> Vec<Option<f32>> {
        const POR_SEGUNDO: f64 = 10.0;
        let total = (self.curva.t.last().copied().unwrap_or(0.0) * POR_SEGUNDO) as usize;
        let cuadro = |i: usize| self.curva.t.partition_point(|t| *t < i as f64 / POR_SEGUNDO);
        (0..total)
            .map(|i| {
                let parte = &self.curva.midi[cuadro(i)..cuadro(i + 1)];
                let suenan: Vec<f64> = parte.iter().copied().filter(|m| m.is_finite()).collect();
                (suenan.len() * 2 > parte.len()).then(|| mediana(&suenan) as f32)
            })
            .collect()
    }

    fn posibles_solos(&self, todos: &[Suena]) -> Vec<Tramo> {
        /// Sol 3: una base de guitarra rara vez pasa de ahí, un solo rara vez se queda debajo.
        const MELODIA: f64 = 55.0;
        // quien sopla respira: en siete segundos puede callar más de la mitad y seguir en el mismo solo
        let (piso, margen, basta) = match self.instrumento {
            Instrumento::Guitarra => (MELODIA, 0.3, 0.6),
            _ => (f64::NEG_INFINITY, 0.5, 0.35),
        };
        let voz = todos.iter().find(|s| s.instrumento == Instrumento::Voz && s.instrumento != self.instrumento);
        let canta = voz.map_or(f64::INFINITY, |v| 0.12 * percentil(&v.volumen, 95.0));
        let lleva = |s: usize| {
            let los_demas = todos.iter().filter(|o| o.instrumento != self.instrumento).map(|o| o.volumen[s]);
            voz.is_none_or(|v| v.volumen[s] < canta)
                && self.volumen[s] >= margen * los_demas.fold(0.0, f64::max)
                && self.con_altura(s, piso)
        };
        tramos_largos(&(0..self.volumen.len()).map(lleva).collect::<Vec<_>>(), basta)
    }
}

/// Donde `lleva` es cierto al menos en esa parte de cada siete segundos: ni un respiro corta el solo ni una frase
/// suelta lo inventa.
fn tramos_largos(lleva: &[bool], basta: f64) -> Vec<Tramo> {
    const MINIMO: usize = 8;
    let segundos = lleva.len();
    let mayoria = |s: usize| {
        let ventana = &lleva[s.saturating_sub(3)..(s + 4).min(segundos)];
        ventana.iter().filter(|c| **c).count() as f64 > basta * 7.0
    };
    let (mut tramos, mut s) = (Vec::new(), 0);
    while s < segundos {
        let fin = (s..segundos).find(|k| !mayoria(*k)).unwrap_or(segundos);
        if fin - s >= MINIMO {
            tramos.push(Tramo { desde: s.saturating_sub(1) as f64, hasta: (fin + 1).min(segundos) as f64 });
        }
        s = fin.max(s + 1);
    }
    tramos
}

/// Primero el que más parece llevar el solo: la guitarra si tiene alguno; si no, el que más rato lo lleva.
pub fn partes(suenan: &[Suena]) -> Vec<Parte> {
    let mut partes: Vec<Parte> = suenan
        .iter()
        .map(|s| Parte { instrumento: s.instrumento, posibles_solos: s.posibles_solos(suenan), contorno: s.contorno() })
        .collect();
    let rato = |p: &Parte| p.posibles_solos.iter().map(|t| t.hasta - t.desde).sum::<f64>();
    let lugar = |p: &Parte| match p.instrumento {
        Instrumento::Guitarra if !p.posibles_solos.is_empty() => f64::INFINITY,
        // cantar no es un solo: solo si no hay otra cosa
        Instrumento::Voz => -1.0,
        _ => rato(p),
    };
    partes.sort_by(|a, b| lugar(b).total_cmp(&lugar(a)));
    partes
}
