//! Con qué perillas de un ampli suena parecido lo que se oye.
//!
//! La ganancia y el ecualizador los lee una red chica (`entrenar/tono.py`), de cómo se reparte la energía y de qué tan
//! llenos están los huecos entre los armónicos. El delay no lo adivina una red: se mide.

use std::sync::OnceLock;

use realfft::RealFftPlanner;
use rten::Model;
use rten_tensor::NdTensor;
use rten_tensor::prelude::*;
use serde::Serialize;

use crate::modelos::{cargar, nodo};
use crate::nota::Nota;
use crate::ritmo::Pulso;
use crate::senal::{bandas_mel, mediana, percentil, promedio_movil};

static TONO: &[u8] = include_bytes!("../modelos/tono.onnx");

const SR: f64 = 22050.0;
const VENTANA: usize = 2048;
/// Con menos que esto no hay de dónde sacarlo.
const NOTAS_MINIMAS: usize = 8;
const SEGUNDOS_MINIMOS: f64 = 4.0;

/// De 0 a 10, con 5 en neutro.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Perilla {
    pub valor: f64,
    /// En ocho de cada diez guitarras de prueba, la de verdad estaba así de cerca.
    pub margen: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Delay {
    pub ms: u32,
    /// De 0 a 100.
    pub mezcla: u32,
    /// A qué figura corresponde en la canción, si calza con alguna.
    pub figura: Option<&'static str>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Tono {
    pub ganancia: Perilla,
    pub bajos: Perilla,
    pub medios: Perilla,
    pub agudos: Perilla,
    pub reverb: Perilla,
    pub delay: Option<Delay>,
}

/// `x22`: la guitarra sola a 22050 Hz. `None` si es muy corta.
pub fn leer(x22: &[f32], notas: &[Nota], pulso: &Pulso, cents: f64) -> Option<Tono> {
    let notas: Vec<Sonada> = notas
        .iter()
        .map(|n| Sonada { ini: n.ini, fin: n.fin, altura: n.midi as f64 + n.bend / 2.0 + cents / 100.0 })
        .filter(|n| n.altura < 90.0 && n.ini * SR + (VENTANA as f64) < x22.len() as f64)
        .collect();
    if notas.len() < NOTAS_MINIMAS || (x22.len() as f64) < SEGUNDOS_MINIMOS * SR {
        return None;
    }
    // los pesos de la red son de guitarras a un mismo volumen
    let nivel = (x22.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x22.len() as f64).sqrt().max(1e-6) as f32;
    let x22: Vec<f32> = x22.iter().map(|v| v / nivel).collect();
    let restos = restos(&x22, &notas);
    let mut rasgos = rasgos(&x22, &notas);
    rasgos.extend(cola(&restos));
    let [ganancia, bajos, medios, agudos, reverb] = perillas(rasgos);
    Some(Tono { ganancia, bajos, medios, agudos, reverb, delay: delay(&x22, pulso) })
}

struct Sonada {
    ini: f64,
    fin: f64,
    /// MIDI, con la afinación de la grabación.
    altura: f64,
}

// ---------------------------------------------------------------- ganancia y ecualizador

/// Los que da `entrenar/tono.py`, o algo más donde tres guitarras reales por un ampli conocido salieron peor.
const MARGENES: [f64; 5] = [2.0, 3.0, 2.0, 2.0, 1.0];

fn perillas(rasgos: Vec<f64>) -> [Perilla; 5] {
    static MODELO: OnceLock<Model> = OnceLock::new();
    let modelo = MODELO.get_or_init(|| cargar(TONO));
    let entrada = NdTensor::from_data([1, rasgos.len()], rasgos.into_iter().map(|v| v as f32).collect::<Vec<_>>());
    let valores = modelo
        .run(vec![(nodo(modelo, "rasgos"), entrada.into())], &[nodo(modelo, "perillas")], None)
        .expect("tantos rasgos como pide el modelo");
    let valores = valores.into_iter().next().and_then(|v| v.into_tensor::<f32>()).expect("salida f32").to_vec();
    std::array::from_fn(|k| Perilla {
        // medio punto es más fino que lo que se puede oír
        valor: (valores[k].max(0.0) as f64 * 2.0).round().min(20.0) / 2.0,
        margen: MARGENES[k],
    })
}

fn rasgos(x: &[f32], notas: &[Sonada]) -> Vec<f64> {
    const SALTO: usize = 512;
    const ZONAS: [(f64, f64); 7] = [
        (80.0, 200.0),
        (200.0, 400.0),
        (400.0, 800.0),
        (800.0, 1600.0),
        (1600.0, 3000.0),
        (3000.0, 5000.0),
        (5000.0, 8000.0),
    ];
    let cuadros = magnitudes(x, SALTO);
    let db = |energia: f64| 10.0 * (energia + 1e-12).log10();
    let volumen: Vec<f64> = cuadros.iter().map(|c| db(c.iter().map(|v| v * v).sum())).collect();
    let piso = percentil(&volumen, 95.0) - 22.0;
    let (cuadros, volumen): (Vec<_>, Vec<_>) = cuadros.into_iter().zip(volumen).filter(|(_, v)| *v > piso).unzip();

    let mel = bandas_mel(VENTANA, 40);
    let bandas: Vec<Vec<f64>> = cuadros
        .iter()
        .map(|c| {
            let banda: Vec<f64> =
                mel.iter().map(|b| b.iter().map(|&(k, peso)| peso * c[k] * c[k]).sum::<f64>()).collect();
            let total = db(banda.iter().sum());
            banda.into_iter().map(|e| (db(e) - total).max(-80.0)).collect()
        })
        .collect();
    let de_la_banda = |k: usize| media_y_desviacion(&bandas.iter().map(|b| b[k]).collect::<Vec<_>>());
    let resumen: Vec<(f64, f64)> = (0..mel.len()).map(de_la_banda).collect();

    // entre los armónicos de una guitarra limpia no hay casi nada; la distorsión llena esos huecos
    let relieve = ZONAS.iter().map(|&(desde, hasta)| {
        let bin = |hz: f64| (hz * VENTANA as f64 / SR).ceil() as usize;
        let diferencias = cuadros.iter().map(|c| {
            let mut zona: Vec<f64> = c[bin(desde)..bin(hasta)].iter().map(|v| (v + 1e-9).ln()).collect();
            zona.sort_by(f64::total_cmp);
            let en = |parte: f64| zona[(parte * zona.len() as f64) as usize];
            en(0.95) - en(0.4)
        });
        diferencias.sum::<f64>() / cuadros.len() as f64 / 3.0
    });
    let fuerte = percentil(&volumen, 95.0);
    let saltos: f64 = volumen.windows(2).map(|p| (p[1] - p[0]).abs()).sum::<f64>() / (volumen.len() - 1).max(1) as f64;
    let alturas: Vec<f64> = notas.iter().map(|n| n.altura).collect();
    let (altura, rango) = media_y_desviacion(&alturas);

    let mut salida: Vec<f64> = resumen.iter().map(|(media, _)| media / 20.0).collect();
    salida.extend(resumen.iter().map(|(_, desviacion)| desviacion / 10.0));
    salida.extend(relieve);
    salida.extend([75.0, 50.0, 25.0, 10.0].map(|p| (fuerte - percentil(&volumen, p)) / 10.0));
    salida.extend([saltos / 3.0, (altura - 60.0) / 12.0, rango / 12.0, (percentil(&alturas, 10.0) - 60.0) / 12.0]);
    salida
}

fn media_y_desviacion(x: &[f64]) -> (f64, f64) {
    let media = x.iter().sum::<f64>() / x.len() as f64;
    (media, (x.iter().map(|v| (v - media).powi(2)).sum::<f64>() / x.len() as f64).sqrt())
}

fn magnitudes(x: &[f32], salto: usize) -> Vec<Vec<f64>> {
    let fase = |i: usize| 2.0 * std::f64::consts::PI * i as f64 / VENTANA as f64;
    let ventana: Vec<f64> = (0..VENTANA).map(|i| 0.5 - 0.5 * fase(i).cos()).collect();
    let fft = RealFftPlanner::<f64>::new().plan_fft_forward(VENTANA);
    let (mut entrada, mut salida) = (fft.make_input_vec(), fft.make_output_vec());
    x.windows(VENTANA)
        .step_by(salto)
        .map(|tramo| {
            entrada.iter_mut().zip(tramo.iter().zip(&ventana)).for_each(|(e, (x, h))| *e = *x as f64 * h);
            fft.process(&mut entrada, &mut salida).expect("largos fijos");
            salida.iter().map(|z| z.norm()).collect()
        })
        .collect()
}

// ---------------------------------------------------------------- lo que queda sonando

const SALTO: usize = 256;
const POR_SEGUNDO: f64 = SR / SALTO as f64;
/// Cuánto se mira después de cada ataque.
const LARGO: usize = (1.05 * POR_SEGUNDO) as usize;

/// Lo que suena cada nota desde que terminó y mientras otra no la tapa, en décadas respecto de su ataque. `NaN` antes de
/// eso y donde no se puede saber.
fn restos(x: &[f32], notas: &[Sonada]) -> Vec<Vec<f64>> {
    let mut con_borde = vec![0f32; VENTANA / 2];
    con_borde.extend_from_slice(x);
    con_borde.resize(con_borde.len() + VENTANA, 0.0);
    let mut espectro = magnitudes(&con_borde, SALTO);
    espectro.truncate(x.len() / SALTO);
    let cuadro = |t: f64| (t * POR_SEGUNDO).round_ties_even() as usize;
    let sonido = |altura: f64, desde: usize, cuantos: usize| -> Vec<f64> {
        let bins: Vec<usize> = (1..=4)
            .map(|h| 440.0 * 2f64.powf((altura - 69.0) / 12.0) * h as f64 / SR * VENTANA as f64)
            .map(|k| k.round_ties_even() as usize)
            .collect();
        let energia = |c: &Vec<f64>| bins.iter().flat_map(|&k| &c[k - 1..k + 2]).map(|v| v * v).sum::<f64>();
        espectro.iter().skip(desde).take(cuantos).map(|c| (energia(c) + 1e-12).log10()).collect()
    };
    let mut salida = Vec::new();
    for (i, nota) in notas.iter().enumerate() {
        let (q, fin) = (cuadro(nota.ini), cuadro(nota.fin));
        if q + 8 >= espectro.len() {
            continue;
        }
        let ataque = sonido(nota.altura, q + 2, fin.min(q + 12).max(q + 4) - q - 2);
        let ataque = ataque.iter().sum::<f64>() / ataque.len() as f64;
        let mut suya: Vec<f64> = sonido(nota.altura, q, LARGO).into_iter().map(|v| v - ataque).collect();
        suya.resize(LARGO, f64::NAN);
        suya[..(fin + 3).saturating_sub(q).min(LARGO)].fill(f64::NAN);
        for (j, otra) in notas.iter().enumerate() {
            if j != i && chocan(nota.altura, otra.altura) && otra.fin > nota.ini && otra.ini < nota.ini + 1.1 {
                let desde = cuadro(otra.ini).saturating_sub(q + 3).min(LARGO);
                let hasta = (cuadro(otra.fin) + 4).saturating_sub(q).clamp(desde, LARGO);
                suya[desde..hasta].fill(f64::NAN);
            }
        }
        salida.push(suya);
    }
    salida
}

/// Comparten armónicos: no se puede saber de cuál es lo que suena.
fn chocan(a: f64, b: f64) -> bool {
    let distancia = (a - b).abs();
    distancia < 1.5 || [12.0, 19.0, 24.0, 28.0, 31.0, 36.0].iter().any(|d| (distancia - d).abs() < 0.8)
}

/// Cuánto ha bajado cada nota a los 30, 90, 160, 260 y 400 ms de terminar: con reverb baja menos.
fn cola(restos: &[Vec<f64>]) -> Vec<f64> {
    [0.03, 0.09, 0.16, 0.26, 0.4]
        .iter()
        .flat_map(|despues| {
            let quedan: Vec<f64> = restos
                .iter()
                .filter_map(|r| {
                    let fin = r.iter().position(|v| !v.is_nan())?;
                    let desde = (fin + (despues * POR_SEGUNDO) as usize).min(LARGO);
                    Some(&r[desde..(desde + 4).min(LARGO)])
                })
                .flatten()
                .copied()
                .filter(|v| !v.is_nan())
                .collect();
            if quedan.len() > 8 { [mediana(&quedan), percentil(&quedan, 25.0)] } else { [-3.0; 2] }
        })
        .collect()
}

/// Un delay suma una copia exacta del sonido un rato después, y eso ondula el espectro entero a un ritmo parejo: el
/// espectro de su logaritmo tiene ahí una punta. Un guitarrista que repite algo a tiempo nunca lo hace tan igual.
fn delay(x: &[f32], pulso: &Pulso) -> Option<Delay> {
    const VENTANA: usize = 1 << 16;
    /// Segundos. Más corto es doblar la guitarra, no repetirla.
    const POSIBLES: (f64, f64) = (0.07, 0.95);
    /// Cuántas veces más alta que lo de alrededor tiene que ser la punta.
    const CLARA: f64 = 11.0;
    /// Más bajo no se nota, y puede ser una batería programada que se coló.
    const SE_ESCUCHA: f64 = 0.07;

    let fase = |i: usize| 2.0 * std::f64::consts::PI * i as f64 / VENTANA as f64;
    let hann: Vec<f64> = (0..VENTANA).map(|i| 0.5 - 0.5 * fase(i).cos()).collect();
    let mut planes = RealFftPlanner::<f64>::new();
    let (ida, vuelta) = (planes.plan_fft_forward(VENTANA), planes.plan_fft_inverse(VENTANA));
    let (mut entrada, mut salida) = (ida.make_input_vec(), ida.make_output_vec());
    let mut espectro = vec![0.0; VENTANA / 2 + 1];
    let mut ventanas = 0.0;
    for desde in (0..=x.len().saturating_sub(VENTANA)).step_by(VENTANA / 4) {
        let tramo = &x[desde..(desde + VENTANA).min(x.len())];
        entrada.fill(0.0);
        entrada.iter_mut().zip(tramo.iter().zip(&hann)).for_each(|(e, (x, h))| *e = *x as f64 * h);
        // los silencios solo traen ruido
        if entrada.iter().map(|v| v * v).sum::<f64>() < 0.001 * VENTANA as f64 {
            continue;
        }
        ida.process(&mut entrada, &mut salida).expect("largos fijos");
        let piso = 1e-7 * salida.iter().map(|z| z.norm_sqr()).fold(0.0, f64::max);
        espectro.iter_mut().zip(&salida).for_each(|(e, z)| *e += (z.norm_sqr() + piso).ln());
        ventanas += 1.0;
    }
    if ventanas == 0.0 {
        return None;
    }
    // queda la ondulación, sin la forma general, y solo donde un delay deja pasar algo
    let forma = promedio_movil(&espectro, 401);
    let bin = |hz: f64| (hz * VENTANA as f64 / SR) as usize;
    let (desde, hasta) = (bin(200.0), bin(3500.0));
    let peso = |k: usize| 0.5 - 0.5 * (2.0 * std::f64::consts::PI * (k - desde) as f64 / (hasta - desde) as f64).cos();
    salida.fill(Default::default());
    for k in desde..hasta {
        salida[k].re = (espectro[k] - forma[k]) / ventanas * peso(k);
    }
    vuelta.process(&mut salida, &mut entrada).expect("largos fijos");
    let escala = 2.0 * (desde..hasta).map(peso).sum::<f64>();
    let muestra = |t: f64| (t * SR) as usize;
    let puntas: Vec<f64> = entrada[muestra(POSIBLES.0)..muestra(POSIBLES.1)].iter().map(|v| v / escala).collect();
    let (mejor, nivel) = puntas.iter().copied().enumerate().max_by(|a, b| a.1.total_cmp(&b.1))?;
    let cerca = &puntas[mejor.saturating_sub(1000)..(mejor + 1000).min(puntas.len())];
    let normal = cerca.iter().map(|v| v.abs()).sum::<f64>() / cerca.len() as f64 * 1.25;
    if nivel < SE_ESCUCHA || nivel < CLARA * normal {
        return None;
    }
    let segundos = (muestra(POSIBLES.0) + mejor) as f64 / SR;
    Some(Delay {
        ms: (segundos * 1000.0).round() as u32,
        mezcla: (100.0 * nivel / (1.0 + nivel)).round() as u32,
        figura: figura(segundos * pulso.bpm / 60.0),
    })
}

fn figura(beats: f64) -> Option<&'static str> {
    const FIGURAS: [(f64, &str); 6] = [
        (0.25, "una semicorchea"),
        (1.0 / 3.0, "una corchea de tresillo"),
        (0.5, "una corchea"),
        (2.0 / 3.0, "una negra de tresillo"),
        (0.75, "una corchea con puntillo"),
        (1.0, "una negra"),
    ];
    FIGURAS.iter().find(|(largo, _)| (beats / largo - 1.0).abs() < 0.03).map(|(_, nombre)| *nombre)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Una guitarra de mentira tocando una melodía dispareja, con silencios.
    fn tocar() -> (Vec<Nota>, Vec<f32>) {
        const PASOS: [(f64, f64, i32); 9] = [
            (0.0, 0.3, 57),
            (0.45, 0.25, 64),
            (0.8, 0.5, 60),
            (1.7, 0.2, 67),
            (2.0, 0.35, 62),
            (2.75, 0.6, 59),
            (3.8, 0.25, 65),
            (4.1, 0.2, 70),
            (4.45, 0.7, 61),
        ];
        let notas: Vec<Nota> = [0.2, 6.1]
            .iter()
            .flat_map(|vuelta| {
                PASOS.iter().map(move |&(ini, dur, midi)| Nota::nueva(vuelta + ini, vuelta + ini + dur, midi))
            })
            .collect();
        let mut x = vec![0f32; (12.5 * SR) as usize];
        for nota in &notas {
            let hz = 440.0 * 2f64.powf((nota.midi as f64 - 69.0) / 12.0);
            for (i, v) in x.iter_mut().skip((nota.ini * SR) as usize).take((nota.dur() * SR) as usize).enumerate() {
                let t = i as f64 / SR;
                let apagar = ((nota.dur() - t) / 0.02).min(1.0);
                let onda: f64 = (1..=8).map(|h| (std::f64::consts::TAU * hz * h as f64 * t).sin() / h as f64).sum();
                *v += (0.3 * onda * (-2.0 * t).exp() * apagar) as f32;
            }
        }
        (notas, x)
    }

    fn pulso_a(bpm: f64) -> Pulso {
        Pulso { beats: (0..30).map(|b| b as f64 * 60.0 / bpm).collect(), unos: vec![0], bpm }
    }

    #[test]
    fn oye_el_delay_y_dice_que_figura_es() {
        let (notas, seca) = tocar();
        assert_eq!(leer(&seca, &notas, &pulso_a(120.0), 0.0).unwrap().delay, None);
        let atras = (0.375 * SR) as usize;
        let mut x = seca.clone();
        for (i, v) in seca.iter().enumerate().take(seca.len() - atras) {
            x[i + atras] += 0.35 * v;
        }
        let delay = leer(&x, &notas, &pulso_a(120.0), 0.0).unwrap().delay.expect("se oye claro");
        assert!(delay.ms.abs_diff(375) <= 1, "{delay:?}");
        assert!(delay.mezcla.abs_diff(26) <= 5, "{delay:?}");
        assert_eq!(delay.figura, Some("una corchea con puntillo"));
    }

    #[test]
    fn saturar_sube_la_ganancia() {
        let (notas, limpia) = tocar();
        let saturada: Vec<f32> = limpia.iter().map(|v| (v * 60.0).tanh()).collect();
        let ganancia = |x: &[f32]| leer(x, &notas, &pulso_a(120.0), 0.0).unwrap().ganancia.valor;
        assert!(ganancia(&limpia) < 3.0, "{}", ganancia(&limpia));
        assert!(ganancia(&saturada) > ganancia(&limpia) + 2.0, "{}", ganancia(&saturada));
    }

    #[test]
    fn de_un_pedazo_muy_corto_no_dice_nada() {
        let (notas, x) = tocar();
        assert_eq!(leer(&x[..(3.0 * SR) as usize], &notas, &pulso_a(120.0), 0.0), None);
    }
}
