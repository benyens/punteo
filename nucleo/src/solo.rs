//! Motor para solos: sigue la altura continua y después decide qué fue bend, ligado, slide o nota nueva.
//!
//! Los modelos de audio a MIDI parten un bend en dos o tres notas; por eso no se usan directo.

use crate::golpes::Golpes;
use crate::modelos::{self, Activaciones, CUADROS_POR_SEGUNDO, NOTAS, PRIMERA_NOTA};
use crate::nota::Nota;
use crate::repaso::repasar;
use crate::senal::{flujo, gradiente, mediana, mediana_movil, percentil, promedio_movil, remuestrear, rms};

/// Resolución de la curva de altura, en segundos.
pub const PASO: f64 = 128.0 / 16000.0;
/// Un cambio de altura más corto que esto es un salto de traste; más largo, un bend o un slide.
const SALTO_DE_TRASTE: f64 = 0.040;
const NOTA_MINIMA: f64 = 0.045;
const MAS_AGUDA: f64 = 91.0;
const SR_NOTAS: f64 = 22050.0;

pub struct Curva {
    pub t: Vec<f64>,
    /// Altura MIDI continua; `NaN` donde no suena nada claro.
    pub midi: Vec<f64>,
}

/// Lo que se midió cada 8 ms.
pub struct Cuadro {
    pub t: f64,
    /// La altura MIDI más probable, aunque no se le pueda creer.
    pub midi: f64,
    /// De 0 a 1; 0 también si suena mucho más bajo que el resto.
    pub confianza: f64,
}

/// `x`: mono.
pub fn cuadros(x: &[f32], sr: u32) -> Vec<Cuadro> {
    let mut x16 = remuestrear(x, sr, 16000);
    x16.resize(x16.len() + 2048, 0.0);
    // dos pasadas corridas medio cuadro dan resolución de 8 ms en vez de 16
    let (a, b) = (modelos::altura(&x16), modelos::altura(&x16[128..]));
    let piso = percentil(&[a.db.as_slice(), &b.db].concat(), 95.0) - 38.0;
    let mut cuadros: Vec<Cuadro> = [(&a, 0.0), (&b, PASO)]
        .into_iter()
        .flat_map(|(pasada, corrimiento)| {
            (0..pasada.t.len()).map(move |k| Cuadro {
                t: pasada.t[k] + corrimiento,
                midi: 69.0 + 12.0 * (pasada.hz[k].max(1.0) / 440.0).log2(),
                confianza: if pasada.db[k] > piso { pasada.confianza[k] } else { 0.0 },
            })
        })
        .collect();
    cuadros.sort_by(|p, q| p.t.total_cmp(&q.t));
    cuadros
}

impl Curva {
    /// `x`: mono. `mas_grave`: la nota más baja que puede dar el instrumento.
    pub fn de(x: &[f32], sr: u32, mas_grave: i32) -> Self {
        Self::creible(&cuadros(x, sr), mas_grave)
    }

    pub fn creible(cuadros: &[Cuadro], mas_grave: i32) -> Self {
        let rango = mas_grave as f64 - 1.0..MAS_AGUDA + 1.0;
        let creer = |c: &Cuadro| if c.confianza >= 0.5 && rango.contains(&c.midi) { c.midi } else { f64::NAN };
        Self { t: cuadros.iter().map(|c| c.t).collect(), midi: cuadros.iter().map(creer).collect() }
    }

    /// Cuántos cents está corrida la grabación respecto de La 440, y qué tan pareja es la medida (0 a 1).
    pub fn cents(&self) -> (f64, f64) {
        let quietas: Vec<f64> = self
            .midi
            .iter()
            .zip(gradiente(&self.midi))
            .filter(|(m, d)| m.is_finite() && d.abs() < 0.04)
            .map(|(m, _)| *m)
            .collect();
        if quietas.len() < 20 {
            return (0.0, 0.0);
        }
        let vuelta = std::f64::consts::TAU;
        let n = quietas.len() as f64;
        let (re, im) =
            quietas.iter().fold((0.0, 0.0), |(re, im), m| (re + (vuelta * m).cos() / n, im + (vuelta * m).sin() / n));
        (im.atan2(re) / vuelta * 100.0, re.hypot(im))
    }
}

/// Notas de una guitarra que toca una nota a la vez. `x22`: la misma señal a 22050 Hz.
pub fn transcribir(curva: &Curva, activaciones: &Activaciones, golpes: &Golpes, x22: &[f32], cents: f64) -> Vec<Nota> {
    let altura: Vec<f64> = curva.midi.iter().map(|m| m - cents / 100.0).collect();
    let puas = golpes.puas();
    let mut notas: Vec<Nota> = Vec::new();
    for (desde, hasta) in tramos_con_altura(&altura) {
        if (hasta - desde) as f64 * PASO < NOTA_MINIMA {
            continue;
        }
        let tramo = mediana_movil(&tapar_hoyos(&altura[desde..hasta]), 3);
        let t0 = curva.t[desde];
        let mut cortes: Vec<usize> = puas
            .iter()
            .map(|t| ((t - t0) / PASO).round_ties_even())
            .filter(|k| *k > 4.0 && *k < (hasta - desde) as f64 - 3.0)
            .map(|k| k as usize)
            .collect();
        cortes.insert(0, 0);
        cortes.push(hasta - desde);
        cortes.dedup();
        for (i, par) in cortes.windows(2).enumerate() {
            let inicio = t0 + par[0] as f64 * PASO;
            let con_pua = i > 0
                || puas.iter().any(|t| (t - inicio).abs() < 0.05)
                || notas.last().is_none_or(|n| n.fin < t0 - 0.06);
            let sigue_a_otra = i > 0 && !notas.is_empty();
            let previa = sigue_a_otra.then(|| &tramo[par[0].saturating_sub(4)..par[0]]);
            notas.extend(notas_de_pulsada(&tramo[par[0]..par[1]], inicio, con_pua, previa));
        }
    }
    notas.sort_by(|a, b| a.ini.total_cmp(&b.ini));
    let mut notas = limpiar(repasar(notas, golpes), activaciones, x22);
    marcar_ligados(&mut notas, x22);
    notas
}

fn tramos_con_altura(altura: &[f64]) -> Vec<(usize, usize)> {
    let suena = |i: usize| altura.get(i).is_some_and(|m| m.is_finite());
    let (mut tramos, mut i) = (Vec::new(), 0);
    while i < altura.len() {
        if !suena(i) {
            i += 1;
            continue;
        }
        let mut fin = i;
        // un hoyo de hasta 4 cuadros no corta la nota
        while let Some(k) = (1..=4).find(|k| suena(fin + k)) {
            fin += k;
        }
        tramos.push((i, fin + 1));
        i = fin + 1;
    }
    tramos
}

fn tapar_hoyos(x: &[f64]) -> Vec<f64> {
    let (xs, ys): (Vec<f64>, Vec<f64>) =
        x.iter().enumerate().filter(|(_, v)| v.is_finite()).map(|(i, v)| (i as f64, *v)).unzip();
    (0..x.len()).map(|i| crate::senal::interpolar(i as f64, &xs, &ys)).collect()
}

/// Un tramo donde la altura se mueve en una sola dirección.
#[derive(Clone, Copy)]
struct Movimiento {
    desde: usize,
    hasta: usize,
    semitonos: f64,
    /// Segundos entre el 15% y el 85% del recorrido.
    demora: f64,
}

impl Movimiento {
    fn lento(&self) -> bool {
        self.demora > SALTO_DE_TRASTE
    }
}

fn movimientos(altura: &[f64]) -> Vec<Movimiento> {
    if altura.len() < 6 {
        return Vec::new();
    }
    let suave = promedio_movil(altura, 3);
    let sentido: Vec<i8> = gradiente(&suave)
        .into_iter()
        .map(|d| d / PASO)
        .map(|semitonos_por_segundo| match semitonos_por_segundo {
            v if v > 5.0 => 1,
            v if v < -5.0 => -1,
            _ => 0,
        })
        .collect();
    let mut hallados = Vec::new();
    let mut i = 0;
    while i < sentido.len() {
        let s = sentido[i];
        if s == 0 {
            i += 1;
            continue;
        }
        let mut fin = i;
        while fin + 1 < sentido.len() {
            let adelante = &sentido[fin + 1..(fin + 5).min(sentido.len())];
            if sentido[fin + 1] != s && !(adelante.contains(&s) && !adelante.contains(&-s)) {
                break;
            }
            fin += 1;
        }
        let avanza = |a: usize, b: usize| (suave[b] - suave[a]) * s as f64 > 0.012;
        let (mut a, mut b) = (i, fin);
        while a > 0 && avanza(a - 1, a) {
            a -= 1;
        }
        while b + 1 < suave.len() && avanza(b, b + 1) {
            b += 1;
        }
        hallados.push((a, b, suave[b] - suave[a]));
        i = fin + 1;
    }
    // idas y vueltas parecidas, a 4 o más por segundo: es vibrato ancho, no bends
    let mut es_vibrato = vec![false; hallados.len()];
    for (k, w) in hallados.windows(3).enumerate() {
        let (p, q, r) = (w[0], w[1], w[2]);
        if w.iter().all(|m| m.2.abs() < 1.6)
            && p.2 * q.2 < 0.0
            && q.2 * r.2 < 0.0
            && (r.0 as f64 - p.0 as f64) * PASO < 0.26
            && (p.2 + q.2).abs() < 0.5
        {
            es_vibrato[k..k + 3].fill(true);
        }
    }
    hallados
        .into_iter()
        .zip(es_vibrato)
        .filter(|((_, _, d), vibrato)| !vibrato && d.abs() >= 0.6)
        .map(|((desde, hasta, semitonos), _)| {
            let llega = |fraccion: f64| {
                (desde..=hasta).position(|k| (suave[k] - suave[desde]) / semitonos > fraccion).unwrap_or(0) as f64
            };
            Movimiento { desde, hasta, semitonos, demora: (llega(0.85) - llega(0.15)) * PASO }
        })
        .collect()
}

/// Notas que salen de un solo golpe de púa: la primera, y las que se le ligan o deslizan.
fn notas_de_pulsada(altura: &[f64], t0: f64, con_pua: bool, previa: Option<&[f64]>) -> Vec<Nota> {
    if altura.len() < 3 {
        return Vec::new();
    }
    let mut altura = altura;
    let mut movs = movimientos(altura);
    // la altura de la nota siguiente se asoma unos cuadros antes de su ataque: no es parte de esta
    if let Some(m) = movs.last().copied()
        && ((altura.len() - m.desde) as f64) * PASO < 0.055
        && m.desde > 3
    {
        altura = &altura[..m.desde + 1];
        movs.pop();
    }
    let mut niveles = niveles(altura, &movs);
    // y al revés: los primeros cuadros todavía leen la nota anterior
    if let (Some(previa), Some(m)) = (previa, movs.first())
        && !previa.is_empty()
        && (m.desde as f64) * PASO < 0.05
        && !m.lento()
        && (mediana(previa) - niveles[0]).abs() < 0.7
    {
        movs.remove(0);
        niveles.remove(0);
    }

    let mut salida = Vec::new();
    let mut doblada = 0.0;
    let mut nota = Nota::nueva(t0, t0, niveles[0].round_ties_even() as i32);
    nota.ligada = !con_pua;
    for (m, &nivel) in movs.iter().zip(&niveles[1..]) {
        let sobre_la_nota = nivel - nota.midi as f64;
        if m.lento() && ((m.semitonos > 0.0 && sobre_la_nota <= 4.3) || doblada > 0.0) && sobre_la_nota > 0.6 {
            doblada = sobre_la_nota;
            nota.bend = nota.bend.max(sobre_la_nota);
            continue;
        }
        if doblada > 0.0 && m.lento() && sobre_la_nota.abs() <= 0.6 {
            doblada = 0.0;
            continue;
        }
        let destino = nivel.round_ties_even() as i32;
        if destino == nota.midi && doblada == 0.0 {
            continue;
        }
        let cambio = (m.desde + m.hasta) / 2;
        salida.extend(cerrar(nota, t0, cambio, altura, m.desde));
        doblada = 0.0;
        nota = Nota::nueva(t0 + cambio as f64 * PASO, t0, destino);
        nota.slide = m.lento() || m.semitonos.abs() > 5.5;
        nota.ligada = !nota.slide;
    }
    salida.extend(cerrar(nota, t0, altura.len(), altura, altura.len()));
    salida
}

/// La altura de cada parte quieta, entre un movimiento y el siguiente.
fn niveles(altura: &[f64], movs: &[Movimiento]) -> Vec<f64> {
    let mut bordes = vec![0];
    bordes.extend(movs.iter().flat_map(|m| [m.desde, m.hasta]));
    bordes.push(altura.len());
    bordes
        .chunks_exact(2)
        .map(|par| {
            let (a, b) = (par[0].min(par[1]), par[0].max(par[1]));
            let parte = &altura[a.min(altura.len() - 1)..(b + 1).min(altura.len())];
            mediana(parte)
        })
        .collect()
}

/// Termina la nota en el cuadro `fin` y le anota bend y vibrato. `quieta`: hasta dónde la altura es suya.
fn cerrar(mut nota: Nota, t0: f64, fin: usize, altura: &[f64], quieta: usize) -> Option<Nota> {
    nota.fin = t0 + fin as f64 * PASO;
    if nota.dur() < NOTA_MINIMA - PASO {
        return None;
    }
    let desde = ((nota.ini - t0) / PASO).round_ties_even().max(0.0) as usize;
    let hasta = (quieta + 1).min(altura.len());
    let relativa: Vec<f64> = altura.get(desde..hasta).unwrap_or(&[]).iter().map(|m| m - nota.midi as f64).collect();
    let largo = relativa.len();
    if nota.bend > 0.0 && largo > 5 {
        let mut suave = promedio_movil(&relativa, 5);
        // los primeros 80 ms pueden traer todavía la altura de la nota anterior: el bend parte de su mínimo
        let arranque = (0..largo.min(10)).min_by(|a, b| suave[*a].total_cmp(&suave[*b])).unwrap_or(0);
        let minimo = suave[arranque];
        suave[..arranque].fill(minimo);
        let puntos = largo.min(24);
        let mut cuadros: Vec<usize> = (0..puntos).map(|i| i * (largo - 1) / (puntos - 1)).collect();
        cuadros.dedup();
        nota.curva = cuadros.into_iter().map(|i| (i as f64 * PASO, suave[i].clamp(0.0, nota.bend + 0.5))).collect();
    }
    if largo as f64 * PASO > 0.28 {
        nota.vibrato = tiene_vibrato(&relativa[largo / 3..]);
    }
    Some(nota)
}

pub fn tiene_vibrato(altura: &[f64]) -> bool {
    let centro = promedio_movil(altura, 25);
    let vaiven: Vec<f64> = altura.iter().zip(&centro).map(|(a, c)| a - c).collect();
    let cruces = vaiven.windows(2).filter(|p| p[0].is_sign_negative() != p[1].is_sign_negative()).count();
    let hz = cruces as f64 / 2.0 / (vaiven.len() as f64 * PASO);
    let media = vaiven.iter().sum::<f64>() / vaiven.len() as f64;
    let desviacion = (vaiven.iter().map(|v| (v - media).powi(2)).sum::<f64>() / vaiven.len() as f64).sqrt();
    hz > 3.5 && hz < 9.0 && desviacion > 0.08 && desviacion < 0.7
}

/// Qué tan segura está la red de que la nota suena, promediada en lo que dura.
pub fn fuerza(nota: &Nota, activaciones: &Activaciones) -> f64 {
    let desde = (nota.ini * CUADROS_POR_SEGUNDO) as usize;
    let hasta = (desde + 2).max((nota.fin * CUADROS_POR_SEGUNDO) as usize).min(activaciones.nota.len());
    let tecla = (nota.midi - PRIMERA_NOTA) as usize;
    let teclas = tecla.saturating_sub(1)..(tecla + 2 + nota.bend.ceil() as usize).min(NOTAS);
    let cuadros = activaciones.nota.get(desde..hasta).unwrap_or(&[]);
    let suma: f64 = cuadros.iter().map(|c| c[teclas.clone()].iter().fold(0f32, |a, b| a.max(*b)) as f64).sum();
    suma / cuadros.len().max(1) as f64
}

fn limpiar(mut notas: Vec<Nota>, activaciones: &Activaciones, x22: &[f32]) -> Vec<Nota> {
    for nota in &mut notas {
        nota.fuerza = fuerza(nota, activaciones);
    }
    for i in 1..notas.len() {
        notas[i - 1].fin = notas[i - 1].fin.min(notas[i].ini);
    }
    let volumen: Vec<f64> = notas
        .iter()
        .map(|n| {
            let (a, b) = ((n.ini * SR_NOTAS) as usize, (n.fin.min(n.ini + 0.12) * SR_NOTAS) as usize);
            let golpe = x22.get(a..b.min(x22.len())).unwrap_or(&[]);
            if golpe.is_empty() { -99.0 } else { 20.0 * (rms(golpe) + 1e-9).log10() }
        })
        .collect();
    let inicios: Vec<f64> = notas.iter().map(|n| n.ini).collect();
    let mut quedan: Vec<Nota> = Vec::new();
    for (nota, db) in notas.into_iter().zip(&volumen) {
        let alrededor: Vec<f64> =
            inicios.iter().zip(&volumen).filter(|(t, _)| (*t - nota.ini).abs() < 2.0).map(|(_, v)| *v).collect();
        // ecos del delay y restos de otros instrumentos suenan mucho más bajo que lo de alrededor
        let es_eco = *db < percentil(&alrededor, 85.0) - 10.0;
        let dudosa = nota.fuerza < 0.35 || (nota.dur() < 0.06 && nota.fuerza < 0.5);
        if es_eco || dudosa || nota.dur() < NOTA_MINIMA - PASO {
            continue;
        }
        // un ligado a la misma nota no existe: es la anterior que sigue sonando
        if let Some(ultima) = quedan.last_mut()
            && ultima.midi == nota.midi
            && (nota.ligada || nota.slide)
            && nota.bend == 0.0
            && nota.ini - ultima.fin < 0.05
        {
            ultima.fin = nota.fin;
            continue;
        }
        quedan.push(nota);
    }
    // después de un silencio siempre hay púa
    for i in 0..quedan.len() {
        if i == 0 || quedan[i].ini - quedan[i - 1].fin > 0.06 {
            quedan[i].ligada = false;
            quedan[i].slide = false;
        }
    }
    quedan
}

/// Hammer-on y pull-off: cambia la nota sin silencio y casi sin golpe.
fn marcar_ligados(notas: &mut [Nota], x22: &[f32]) {
    let golpes = flujo(x22, 513);
    let golpe: Vec<f64> = notas
        .iter()
        .map(|n| {
            let q = (n.ini * SR_NOTAS / 128.0) as usize;
            golpes
                .get(q.saturating_sub(5)..(q + 9).min(golpes.len()))
                .unwrap_or(&[])
                .iter()
                .copied()
                .fold(0.0, f64::max)
        })
        .collect();
    for i in 1..notas.len() {
        let salto = (notas[i].midi - notas[i - 1].midi).abs();
        let pegada = notas[i].ini - notas[i - 1].fin <= 0.03;
        if notas[i].slide || notas[i - 1].bend > 0.0 || !(1..=5).contains(&salto) || !pegada {
            if salto == 0 || salto > 5 {
                notas[i].ligada = false;
            }
            continue;
        }
        let cerca: Vec<f64> =
            notas.iter().zip(&golpe).filter(|(n, _)| (n.ini - notas[i].ini).abs() < 4.0).map(|(_, g)| *g).collect();
        notas[i].ligada = golpe[i] < 0.55 * percentil(&cerca, 60.0);
    }
}
