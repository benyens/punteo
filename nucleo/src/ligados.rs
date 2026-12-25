//! Qué notas llevan púa, cuáles llegan ligadas (hammer-on y pull-off) y cuáles deslizando.
//!
//! Con distorsión todo suena igual de fuerte, así que el volumen no sirve para distinguirlas. Dos redes chicas
//! (`entrenar/ligados.py`) miran cada cambio de nota: una, si hay un golpe de púa en el espectro; la otra, si la
//! altura saltó de una nota a la siguiente o pasó por los trastes del camino.

use std::sync::OnceLock;

use realfft::{RealFftPlanner, RealToComplex};
use rten::Model;
use rten_tensor::NdTensor;
use rten_tensor::prelude::*;

use crate::digitacion::JUNTAS;
use crate::modelos::{cargar, nodo};
use crate::nota::Nota;
use crate::senal::bandas_mel;

static LIGADOS: &[u8] = include_bytes!("../modelos/ligados.onnx");

const SR: f64 = 22050.0;
/// Con más silencio que esto entre dos notas, la segunda lleva púa.
const PEGADAS: f64 = 0.06;
/// Lo más que alcanza un dedo para ligar.
const ALCANCE: i32 = 5;

/// `notas`: en orden de inicio. `x22`: la guitarra a 22050 Hz.
pub fn marcar(notas: &mut [Nota], x22: &[f32], cents: f64) {
    for nota in notas.iter_mut() {
        (nota.ligada, nota.slide) = (false, false);
    }
    let cambios: Vec<usize> = (1..notas.len()).filter(|&i| sigue_a_la_anterior(notas, i)).collect();
    if cambios.is_empty() {
        return;
    }
    let mut oido = Oido::new(x22);
    for (&i, (pua, desliza)) in cambios.iter().zip(oido.escuchar(notas, &cambios, cents)) {
        let salto = (notas[i].midi - notas[i - 1].midi).abs();
        // en uno o dos semitonos casi no hay camino que oír, y un vibrato o un bend lo imitan
        let seguro = if salto > 2 { 0.5 } else { 0.85 };
        if pua < 0.5 {
            notas[i].slide = desliza > seguro;
            notas[i].ligada = !notas[i].slide && salto <= ALCANCE;
        }
    }
}

/// Las dos suenan solas, una pegada a la otra y a distinta altura.
fn sigue_a_la_anterior(notas: &[Nota], i: usize) -> bool {
    let (previa, nota) = (&notas[i - 1], &notas[i]);
    let sola = |i: usize| {
        let junto = |j: usize| notas.get(j).is_some_and(|n| (n.ini - notas[i].ini).abs() < JUNTAS);
        !junto(i + 1) && !(i > 0 && junto(i - 1))
    };
    nota.midi != previa.midi && nota.ini - previa.fin < PEGADAS && sola(i) && sola(i - 1)
}

struct Oido<'a> {
    x22: &'a [f32],
    golpe: Espectro,
    paseo: Espectro,
    bandas: Vec<Vec<(usize, f64)>>,
}

impl<'a> Oido<'a> {
    fn new(x22: &'a [f32]) -> Self {
        Self { x22, golpe: Espectro::new(512, 64), paseo: Espectro::new(1024, 128), bandas: bandas_mel(512, BANDAS) }
    }

    /// Por cada cambio, qué tan probable es que lleve púa y que llegue deslizando.
    fn escuchar(&mut self, notas: &[Nota], cambios: &[usize], cents: f64) -> Vec<(f32, f32)> {
        static MODELO: OnceLock<Model> = OnceLock::new();
        let modelo = MODELO.get_or_init(|| cargar(LIGADOS));
        let [golpe, paseo, pua, desliza] = ["golpe", "paseo", "pua", "desliza"].map(|n| nodo(modelo, n));
        let mut salida = Vec::with_capacity(cambios.len());
        for lote in cambios.chunks(64) {
            let n = lote.len();
            let golpes: Vec<f32> = lote.iter().flat_map(|&i| self.golpe(notas[i].ini)).collect();
            let paseos: Vec<f32> = lote
                .iter()
                .flat_map(|&i| {
                    let corrida = cents / 100.0;
                    let (de, a) = (notas[i - 1].suena_al_terminar() + corrida, notas[i].suena_al_partir() + corrida);
                    self.paseo(notas[i].ini, de, a)
                })
                .collect();
            let entradas = vec![
                (golpe, NdTensor::from_data([n, 1, BANDAS, GOLPE_ANTES + GOLPE_DESPUES], golpes).into()),
                (paseo, NdTensor::from_data([n, 1, ESCALONES, PASEO_ANTES + PASEO_DESPUES], paseos).into()),
            ];
            let valores =
                modelo.run(entradas, &[pua, desliza], None).expect("entradas con la forma que pide el modelo");
            let [puas, deslizan]: [Vec<f32>; 2] = valores
                .into_iter()
                .map(|v| v.into_tensor::<f32>().expect("salida f32").to_vec())
                .collect::<Vec<_>>()
                .try_into()
                .expect("dos salidas");
            salida.extend(puas.into_iter().zip(deslizan));
        }
        salida
    }

    /// Los 128 ms alrededor del cambio, por bandas: 1 es lo más fuerte y 0 está 70 dB más abajo.
    fn golpe(&mut self, t: f64) -> Vec<f32> {
        let cuadros = self.golpe.alrededor(self.x22, t, GOLPE_ANTES, GOLPE_DESPUES);
        let db = |cuadro: &[f32], banda: &[(usize, f64)]| {
            10.0 * (banda.iter().map(|&(k, peso)| peso as f32 * cuadro[k] * cuadro[k]).sum::<f32>() + 1e-12).log10()
        };
        let parche: Vec<f32> =
            self.bandas.iter().flat_map(|banda| cuadros.iter().map(move |cuadro| db(cuadro, banda))).collect();
        let maximo = parche.iter().copied().fold(f32::MIN, f32::max);
        parche.into_iter().map(|v| ((v - maximo + 70.0) / 70.0).clamp(0.0, 1.0)).collect()
    }

    /// Cuánto suena cada altura entre `de` y `a`, y un poco más allá, sumando sus armónicos.
    fn paseo(&mut self, t: f64, de: f64, a: f64) -> Vec<f32> {
        let cuadros = self.paseo.alrededor(self.x22, t, PASEO_ANTES, PASEO_DESPUES);
        let maximo = cuadros.iter().flatten().copied().fold(0.0, f32::max);
        let cuadros: Vec<Vec<f32>> =
            cuadros.iter().map(|c| c.iter().map(|v| (v + 1e-3 * maximo + 1e-9).ln()).collect()).collect();
        let hz: Vec<f64> = (0..ESCALONES)
            .map(|k| -0.2 + 1.4 * k as f64 / (ESCALONES - 1) as f64)
            .map(|u| 440.0 * 2f64.powf((de + u * (a - de) - 69.0) / 12.0))
            .collect();
        let mas_alta = hz[0].max(hz[ESCALONES - 1]);
        let armonicos = (1..=16).take_while(|h| mas_alta * (*h as f64) < 5000.0).count().max(1);
        let suena = |cuadro: &[f32], hz: f64| {
            let suma: f64 = (1..=armonicos)
                .map(|h| {
                    let k = hz * h as f64 / SR * 1024.0;
                    let resto = k.fract();
                    cuadro[k as usize] as f64 * (1.0 - resto) + cuadro[k as usize + 1] as f64 * resto
                })
                .sum();
            suma / armonicos as f64
        };
        let columnas: Vec<Vec<f64>> = cuadros
            .iter()
            .map(|cuadro| {
                let columna: Vec<f64> = hz.iter().map(|hz| suena(cuadro, *hz)).collect();
                let media = columna.iter().sum::<f64>() / ESCALONES as f64;
                columna.into_iter().map(|v| v - media).collect()
            })
            .collect();
        let todos = (ESCALONES * columnas.len()) as f64;
        let desviacion = (columnas.iter().flatten().map(|v| v * v).sum::<f64>() / todos).sqrt() + 1e-6;
        (0..ESCALONES)
            .flat_map(|k| columnas.iter().map(move |c| ((c[k] / desviacion + 3.0) / 6.0).clamp(0.0, 1.0) as f32))
            .collect()
    }
}

const BANDAS: usize = 40;
const GOLPE_ANTES: usize = 22;
const GOLPE_DESPUES: usize = 22;
const ESCALONES: usize = 15;
const PASEO_ANTES: usize = 22;
const PASEO_DESPUES: usize = 14;

struct Espectro {
    ventana: Vec<f32>,
    salto: usize,
    fft: std::sync::Arc<dyn RealToComplex<f32>>,
}

impl Espectro {
    fn new(ventana: usize, salto: usize) -> Self {
        let fase = |i: usize| 2.0 * std::f32::consts::PI * i as f32 / ventana as f32;
        let fft = RealFftPlanner::<f32>::new().plan_fft_forward(ventana);
        Self { ventana: (0..ventana).map(|i| 0.5 - 0.5 * fase(i).cos()).collect(), salto, fft }
    }

    /// Magnitudes de `antes + despues` cuadros; el número `antes` va centrado en `t`.
    fn alrededor(&self, x: &[f32], t: f64, antes: usize, despues: usize) -> Vec<Vec<f32>> {
        let largo = self.ventana.len();
        let centro = (t * SR).round_ties_even() as i64;
        let (mut entrada, mut salida) = (self.fft.make_input_vec(), self.fft.make_output_vec());
        (0..antes + despues)
            .map(|c| {
                let desde = centro + (c as i64 - antes as i64) * self.salto as i64 - largo as i64 / 2;
                for (k, (e, h)) in entrada.iter_mut().zip(&self.ventana).enumerate() {
                    *e = usize::try_from(desde + k as i64).ok().and_then(|i| x.get(i)).unwrap_or(&0.0) * h;
                }
                self.fft.process(&mut entrada, &mut salida).expect("largos fijos");
                salida.iter().map(|z| z.norm()).collect()
            })
            .collect()
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[derive(Clone, Copy)]
    enum Como {
        Pua,
        Ligada,
        Slide,
    }

    /// Una cuerda de mentira que toca `alturas` cada 0,3 s: la púa la apaga, la golpea y la hace brillar de nuevo.
    fn tocar(alturas: &[i32], como: &[Como]) -> (Vec<Nota>, Vec<f32>) {
        const DURA: f64 = 0.3;
        let notas: Vec<Nota> =
            alturas.iter().zip(0..).map(|(m, k)| Nota::nueva(k as f64 * DURA, (k + 1) as f64 * DURA, *m)).collect();
        let (mut fase, mut desde_la_pua, mut azar) = (0.0f64, 0.0f64, 1u32);
        let x = (0..(alturas.len() as f64 * DURA * SR) as usize)
            .map(|i| {
                let t = i as f64 / SR;
                let k = (t / DURA) as usize;
                let en_la_nota = t - k as f64 * DURA;
                let mut midi = alturas[k] as f64;
                match como[k] {
                    Como::Pua if en_la_nota < 1.0 / SR => desde_la_pua = 0.0,
                    Como::Slide if en_la_nota < 0.07 => {
                        let antes = alturas[k - 1] as f64;
                        midi = (antes + (midi - antes) * en_la_nota / 0.07).round();
                    }
                    _ => {}
                }
                desde_la_pua += 1.0 / SR;
                azar = azar.wrapping_mul(1664525).wrapping_add(1013904223);
                let ruido = (azar >> 16) as f64 / 65536.0 - 0.5;
                fase += 440.0 * 2f64.powf((midi - 69.0) / 12.0) / SR;
                let cuerda: f64 = (1..=12)
                    .map(|h| {
                        let h = h as f64;
                        (std::f64::consts::TAU * h * fase).sin() / h * (-desde_la_pua * (0.4 + 1.6 * h)).exp()
                    })
                    .sum();
                let por_apagarse = como.get(k + 1).is_some_and(|c| matches!(c, Como::Pua)) && DURA - en_la_nota < 0.01;
                let golpe = ruido * (-desde_la_pua * 250.0).exp();
                (cuerda * if por_apagarse { 0.1 } else { 1.0 } + golpe) as f32
            })
            .collect();
        (notas, x)
    }

    #[test]
    fn distingue_la_pua_del_ligado_y_del_slide() {
        use Como::*;
        let (mut notas, x) =
            tocar(&[57, 60, 57, 60, 64, 60, 57, 62, 57], &[Pua, Pua, Ligada, Pua, Slide, Ligada, Pua, Slide, Pua]);
        marcar(&mut notas, &x, 0.0);
        let oidas: String = notas
            .iter()
            .map(|n| {
                if n.slide {
                    's'
                } else if n.ligada {
                    'l'
                } else {
                    'p'
                }
            })
            .collect();
        assert_eq!(oidas, "pplpslpsp");
    }

    #[test]
    fn despues_de_un_silencio_o_en_un_acorde_hay_pua() {
        let (mut notas, x) = tocar(&[57, 60, 57, 60], &[Como::Pua, Como::Ligada, Como::Ligada, Como::Ligada]);
        notas[0].fin -= 0.1;
        notas.push(Nota { midi: 48, ..notas[3].clone() });
        marcar(&mut notas, &x, 0.0);
        assert!(notas.iter().enumerate().all(|(i, n)| (n.ligada || n.slide) == (i == 2)), "{notas:?}");
    }
}
