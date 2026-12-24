//! Oír en vivo si sonó la nota que se espera.
//!
//! Saber de antemano qué nota viene es lo que permite responder en unas decenas de milisegundos: no se transcribe,
//! se comprueba. Hay dos maneras. La rápida compara el audio consigo mismo un periodo atrás; sirve para una nota sola
//! y limpia. La segura espera casi una décima y mira si están los armónicos que solo podría poner cada nota esperada;
//! sirve para acordes, con distorsión o si quedó otra cuerda sonando. Los pesos salen de ajustar con tres guitarristas
//! de GuitarSet y comprobar con otros tres.

use std::f64::consts::TAU;

use crate::senal::mediana;

/// Cada cuánto se mira, en segundos.
const PASO: f64 = 0.0055;
/// Lo que se recuerda del audio.
const MEMORIA: f64 = 0.35;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Oido {
    /// Sonó lo que se esperaba.
    Acierto,
    /// Suena otra nota, clara y sostenida: su altura MIDI.
    Otra(i32),
}

pub struct Oyente {
    sr: f64,
    /// Lo último que llegó. `total` cuenta las muestras desde el principio.
    x: Vec<f32>,
    total: u64,
    sin_mirar: usize,
    esperadas: Vec<f64>,
    /// La misma altura que recién sonó: solo vale si la púa vuelve a golpear.
    falta_golpe: bool,
    hubo_golpe: bool,
    /// Lo agudo del ataque más fuerte de hace poco.
    ultimo_ataque: f64,
    desde: u64,
    /// Lo que se oyó en cada una de las últimas miradas.
    miradas: Vec<Option<f64>>,
    /// La nota de la que ya se avisó, buena o mala. Mientras siga vibrando no hay nada nuevo que decir.
    avisada: Option<i32>,
    piso: f64,
    /// Cuánto está corrida la guitarra respecto de La 440, en semitonos. Se aprende de los aciertos.
    corrida: f64,
}

impl Oyente {
    pub fn nuevo(sr: u32) -> Self {
        Self {
            sr: sr as f64,
            x: Vec::new(),
            total: 0,
            sin_mirar: 0,
            esperadas: Vec::new(),
            falta_golpe: false,
            hubo_golpe: false,
            ultimo_ataque: 0.0,
            desde: 0,
            miradas: Vec::new(),
            avisada: None,
            piso: 1e-4,
            corrida: 0.0,
        }
    }

    /// Qué tiene que sonar ahora: alturas MIDI, una o varias a la vez. En un bend, donde termina de subir.
    pub fn esperar(&mut self, alturas: &[f64]) {
        // si hay una en común con lo anterior sigue vibrando sola, y no por eso está tocada de nuevo
        self.falta_golpe =
            alturas.len() > 1 || self.esperadas.iter().any(|a| alturas.iter().any(|b| (a - b).abs() < 0.6));
        self.hubo_golpe = false;
        self.esperadas = alturas.to_vec();
        self.desde = self.total;
        self.miradas.clear();
    }

    /// El volumen de lo último que sonó, de 0 a 1.
    pub fn nivel(&self) -> f64 {
        self.volumen(0.0, 0.05)
    }

    /// Recibe el audio a medida que llega, en bloques de cualquier largo.
    pub fn oir(&mut self, bloque: &[f32]) -> Option<Oido> {
        let paso = (PASO * self.sr) as usize;
        let mut resto = bloque;
        while !resto.is_empty() {
            let (ahora, despues) = resto.split_at(resto.len().min(paso - self.sin_mirar));
            self.x.extend_from_slice(ahora);
            self.total += ahora.len() as u64;
            self.sin_mirar += ahora.len();
            resto = despues;
            if self.sin_mirar < paso {
                break;
            }
            self.sin_mirar = 0;
            let memoria = (MEMORIA * self.sr) as usize;
            if self.x.len() > 2 * memoria {
                self.x.drain(..self.x.len() - memoria);
            }
            let oido = self.mirar();
            if oido.is_some() {
                if oido == Some(Oido::Acierto) {
                    self.avisada = self.esperadas.first().map(|a| a.round() as i32);
                }
                // lo que quedó del bloque ya es de la nota siguiente
                self.x.extend_from_slice(resto);
                self.total += resto.len() as u64;
                return oido;
            }
        }
        None
    }

    fn mirar(&mut self) -> Option<Oido> {
        let fuerte = self.volumen(0.0, 0.012);
        self.piso = (self.piso * 1.002).min(fuerte.max(2e-5));
        if self.esperadas.is_empty() || fuerte < (6.0 * self.piso).max(1e-3) {
            self.miradas.push(None);
            return None;
        }
        let golpe = self.golpe();
        if golpe {
            self.hubo_golpe = true;
            self.avisada = None;
            // una púa contra varias cuerdas da varios golpes seguidos: cuenta desde el primero
            if self.falta_golpe || (self.total - self.desde) as f64 > 0.3 * self.sr {
                self.falta_golpe = false;
                self.desde = self.total;
                self.miradas.clear();
            }
        }
        // la segura se prueba una de cada dos miradas: es la que más trabajo da
        let espera = (self.total - self.desde) as f64 / self.sr;
        let toca_mirar = (self.total / (PASO * self.sr) as u64).is_multiple_of(2);
        if !self.falta_golpe && self.hubo_golpe && espera > 0.09 && toca_mirar && self.estan_sus_armonicos(espera) {
            return Some(Oido::Acierto);
        }
        if self.esperadas.len() > 1 {
            return None;
        }
        let esperada = self.esperadas[0] + self.corrida;
        let altura = self.altura(esperada);
        self.miradas.push(altura);
        if !self.falta_golpe {
            let cerca = |tolerancia: f64| move |m: &Option<f64>| m.is_some_and(|m| (m - esperada).abs() < tolerancia);
            let ultimas = |n: usize| &self.miradas[self.miradas.len().saturating_sub(n)..];
            let clara = self.miradas.len() >= 4 && ultimas(4).iter().all(cerca(0.45));
            // o si no es tan pareja, que lo sea la mayor parte de un rato más largo
            let porfiada =
                self.miradas.len() >= 16 && ultimas(16).iter().copied().filter(|m| cerca(0.6)(m)).count() >= 11;
            if clara || porfiada {
                let ahora = altura.unwrap_or(esperada) - self.esperadas[0];
                self.corrida += 0.2 * (ahora.clamp(-0.4, 0.4) - self.corrida);
                return Some(Oido::Acierto);
            }
        }
        self.otra(esperada)
    }

    /// Avisa una sola vez por cada nota equivocada, y solo si se sostiene.
    fn otra(&mut self, esperada: f64) -> Option<Oido> {
        const MIRADAS: usize = 18;
        let ultimas = self.miradas.get(self.miradas.len().checked_sub(MIRADAS)?..)?;
        let primera = ultimas[0]?;
        let sostenida = ultimas.iter().all(|m| m.is_some_and(|m| (m - primera).abs() < 0.35));
        let nota = (primera - self.corrida).round() as i32;
        if !sostenida || (primera - esperada).abs() < 0.6 || self.avisada == Some(nota) {
            return None;
        }
        self.avisada = Some(nota);
        Some(Oido::Otra(nota))
    }

    /// Volumen entre `hace` segundos atrás y `largo` segundos antes de eso.
    fn volumen(&self, hace: f64, largo: f64) -> f64 {
        let x = self.pedazo(hace, largo);
        (x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len().max(1) as f64).sqrt()
    }

    fn pedazo(&self, hace: f64, largo: f64) -> &[f32] {
        let hasta = self.x.len().saturating_sub((hace * self.sr) as usize);
        &self.x[hasta.saturating_sub((largo * self.sr) as usize)..hasta]
    }

    /// Un golpe de púa: lo agudo sube de repente respecto de lo que venía sonando, y no es solo un roce.
    fn golpe(&mut self) -> bool {
        let agudo = |x: &[f32]| {
            let suma: f64 = x.windows(3).map(|v| ((v[2] - 2.0 * v[1] + v[0]) as f64).powi(2)).sum();
            (suma / x.len().max(1) as f64).sqrt()
        };
        let (ahora, antes) = (agudo(self.pedazo(0.0, 0.006)), agudo(self.pedazo(0.008, 0.038)) + 1e-6);
        self.ultimo_ataque = ahora.max(0.995 * self.ultimo_ataque);
        let mas_fuerte = self.volumen(0.0, 0.012) > 1.5 * self.volumen(0.016, 0.034);
        (ahora > 2.0 * antes && ahora > 0.08 * self.ultimo_ataque) || (mas_fuerte && ahora > 1.3 * antes)
    }

    /// Cuánto se parece lo último que sonó a lo mismo `atraso` muestras antes, de 0 a 1.
    fn parecido(&self, ventana: usize, atraso: usize) -> f64 {
        let n = self.x.len();
        if n < ventana + atraso {
            return 0.0;
        }
        let (a, b) = (&self.x[n - ventana..], &self.x[n - ventana - atraso..n - atraso]);
        let (cruce, energia) = a.iter().zip(b).fold((0f32, 1e-9f32), |(c, e), (p, q)| (c + p * q, e + p * p + q * q));
        (2.0 * cruce / energia) as f64
    }

    /// La altura que suena, buscada hasta una octava a cada lado de la esperada.
    fn altura(&self, esperada: f64) -> Option<f64> {
        let periodo = self.sr / hercios(esperada);
        let ventana = (1.5 * periodo).max(0.007 * self.sr) as usize;
        let paso = (periodo / 60.0).max(1.0) as usize;
        let desde = (periodo / 2.15) as usize;
        let gruesos: Vec<f64> =
            (desde..(2.15 * periodo) as usize + 2).step_by(paso).map(|k| self.parecido(ventana, k)).collect();
        let tope = gruesos.iter().copied().fold(0.0, f64::max);
        if tope < 0.75 {
            return None;
        }
        // el primer parecido casi tan bueno como el mejor: los demás son el mismo periodo repetido
        let i = (1..gruesos.len() - 1)
            .find(|&i| gruesos[i] >= 0.9 * tope && gruesos[i] >= gruesos[i - 1] && gruesos[i] >= gruesos[i + 1])?;
        let base = (desde + i * paso).saturating_sub(paso + 1);
        let finos: Vec<f64> = (base..=base + 2 * paso + 2).map(|k| self.parecido(ventana, k)).collect();
        let j = (1..finos.len() - 1).max_by(|&a, &b| finos[a].total_cmp(&finos[b]))?;
        let (a, b, c) = (finos[j - 1], finos[j], finos[j + 1]);
        let curva = a - 2.0 * b + c;
        let ajuste = if curva.abs() > 1e-12 { (0.5 * (a - c) / curva).clamp(-1.0, 1.0) } else { 0.0 };
        Some(69.0 + 12.0 * (self.sr / ((base + j) as f64 + ajuste) / 440.0).log2())
    }

    fn estan_sus_armonicos(&self, espera: f64) -> bool {
        // el golpe mismo es puro ruido: se mira desde un poco después
        let espectro = Espectro::de(self.pedazo(0.0, (espera - 0.008).min(0.2)), self.sr);
        let corridas = |semitonos: f64| -> Vec<f64> {
            self.esperadas.iter().map(|nota| nota + self.corrida + semitonos).collect()
        };
        let suyo = espectro.puntaje(&corridas(0.0));
        // y que ninguna vecina explique mejor lo que suena; en una nota sola, tampoco sus octavas
        let vecinas: &[f64] =
            if self.esperadas.len() > 1 { &[-2.0, -1.0, 1.0, 2.0] } else { &[-12.0, -1.0, 1.0, 12.0] };
        suyo > 0.0 && vecinas.iter().all(|&s| espectro.puntaje(&corridas(s)) < suyo)
    }
}

/// Un pedacito de audio, listo para preguntar cuánto suena una frecuencia.
struct Espectro {
    ventana: Vec<f64>,
    volumen: f64,
    sr: f64,
}

impl Espectro {
    fn de(x: &[f32], sr: f64) -> Self {
        let n = x.len().max(1) as f64;
        let hann = |i: usize| 0.5 - 0.5 * (TAU * i as f64 / n).cos();
        Self {
            ventana: x.iter().enumerate().map(|(i, v)| *v as f64 * hann(i)).collect(),
            volumen: (x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / n).sqrt(),
            sr,
        }
    }

    /// La magnitud en una sola frecuencia, por Goertzel.
    fn fuerza(&self, f: f64) -> f64 {
        let k = 2.0 * (TAU * f / self.sr).cos();
        let (s1, s2) = self.ventana.iter().fold((0.0, 0.0), |(s1, s2), v| (v + k * s1 - s2, s1));
        (s1 * s1 + s2 * s2 - k * s1 * s2).max(0.0).sqrt() / self.ventana.len() as f64
    }

    /// Qué tan claro es que suenan esas notas y no otras. Mayor que cero: están.
    fn puntaje(&self, notas: &[f64]) -> f64 {
        let ancho = self.sr / self.ventana.len() as f64;
        // en tan poco tiempo, dos notas graves vecinas no se distinguen por sus primeros armónicos
        let mas_grave = (20.0 * ancho).max(100.0);
        let armonicos = |nota: f64| (1..=8).map(move |h| nota + 12.0 * (h as f64).log2());
        // de cada nota: cuánto sobresalen los armónicos que ninguna otra comparte, y qué parte de ellos se distingue
        let vistas: Vec<(f64, f64)> = notas
            .iter()
            .filter_map(|&nota| {
                let compartido =
                    |a: f64| notas.iter().any(|&otra| otra != nota && armonicos(otra).any(|b| (a - b).abs() < 0.7));
                let propios = armonicos(nota).filter(|a| (mas_grave..4000.0).contains(&hercios(*a)) && !compartido(*a));
                let (sobresalen, distingue): (Vec<f64>, Vec<bool>) = propios
                    .take(6)
                    .map(|a| {
                        let f = hercios(a);
                        let lado = (0.06 * f).max(2.0 * ancho);
                        let suya =
                            [-0.2, 0.0, 0.2].map(|d| self.fuerza(hercios(a + d))).into_iter().fold(0.0, f64::max);
                        let vecina = self.fuerza(f - lado).max(self.fuerza(f + lado));
                        let sobresale = ((suya + 1e-9) / (vecina + 1e-9)).ln();
                        (sobresale, sobresale > 0.45 && suya > 0.01 * self.volumen)
                    })
                    .unzip();
                let parte = distingue.iter().filter(|d| **d).count() as f64 / distingue.len().max(1) as f64;
                (!sobresalen.is_empty()).then(|| (mediana(&sobresalen).clamp(-1.5, 3.0), parte))
            })
            .collect();
        if let ([nota], [(sobresalen, parte)]) = (notas, &vistas[..]) {
            // si la que suena es una octava más grave, además están los armónicos impares de esa
            let fuertes = |hs: &[f64]| {
                hs.iter().map(|h| h * hercios(*nota)).filter(|f| *f > 70.0).map(|f| self.fuerza(f)).fold(1e-9, f64::max)
            };
            let abajo = (fuertes(&[0.5, 1.5, 2.5, 3.5]) / fuertes(&[1.0, 2.0, 3.0])).ln();
            return 0.65 * sobresalen + 4.0 * parte - 0.74 * abajo.clamp(-4.0, 3.0) - UMBRAL_NOTA;
        }
        let cuantas = vistas.len().max(1) as f64;
        let media = |que: fn(&(f64, f64)) -> f64| vistas.iter().map(que).sum::<f64>() / cuantas;
        let peor = vistas.iter().map(|n| n.0).fold(f64::INFINITY, f64::min).min(3.0);
        1.5 * media(|n| n.0) + 1.7 * peor + 3.7 * media(|n| n.1) + 0.65 * notas.len() as f64 - UMBRAL_ACORDE
    }
}

const UMBRAL_NOTA: f64 = 5.6;
const UMBRAL_ACORDE: f64 = 3.2;

fn hercios(midi: f64) -> f64 {
    440.0 * 2f64.powf((midi - 69.0) / 12.0)
}
