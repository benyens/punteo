//! Las redes que escuchan: altura (SwiftF0), notas y ataques (Basic Pitch), varias cuerdas a la vez (la
//! propia, `entrenar/`) y pulso (Beat This!). Van dentro del binario, así que cargarlas no puede fallar por un archivo perdido.

use std::collections::HashMap;
use std::sync::OnceLock;

use anyhow::anyhow;
use beat_this::BeatThis;
use rten::{Model, NodeId, Value, ValueOrView, ValueView};
use rten_tensor::prelude::*;
use rten_tensor::{NdTensor, Tensor};

use crate::senal::{fraccion, remuestrear, remuestrear_razon};

static BASIC_PITCH: &[u8] = include_bytes!("../modelos/basic_pitch.onnx");
static CUERDAS: &[u8] = include_bytes!("../modelos/cuerdas.onnx");
static SWIFT_F0: &[u8] = include_bytes!("../modelos/swift_f0.onnx");
static ESPECTRO: &[u8] = include_bytes!("../modelos/mel_spectrogram.onnx");
static BEAT_THIS: &[u8] = include_bytes!("../modelos/beat_this_small.onnx");

pub fn cargar(bytes: &'static [u8]) -> Model {
    Model::load_static_slice(bytes).expect("el modelo va dentro del binario")
}

// ---------------------------------------------------------------- altura

/// Lo que SwiftF0 dice de cada cuadro de 16 ms.
pub struct Altura {
    pub t: Vec<f64>,
    pub hz: Vec<f64>,
    pub confianza: Vec<f64>,
    pub db: Vec<f64>,
}

/// `x`: mono a 16 kHz.
pub fn altura(x: &[f32]) -> Altura {
    const SALTO: usize = 256;
    const VENTANA: usize = 1875;
    const ANTES: usize = 11;
    const DESPUES: usize = 10;
    const SILENCIO: f32 = 1e-3;
    static MODELO: OnceLock<Model> = OnceLock::new();
    let modelo = MODELO.get_or_init(|| cargar(SWIFT_F0));
    let nodo = |nombre: &str| modelo.node_id(nombre).expect("nombre fijo del modelo");
    let limite = |hz: f32| NdTensor::<f32, 0>::from_data([], vec![hz]);

    let total = (x.len() / SALTO).max(1);
    let mut r = Altura { t: Vec::new(), hz: Vec::new(), confianza: Vec::new(), db: Vec::new() };
    for inicio in (0..total).step_by(VENTANA) {
        let fin = (inicio + VENTANA).min(total);
        let izquierda = inicio.saturating_sub(ANTES);
        let hasta = if fin < total { ((fin + DESPUES) * SALTO).min(x.len()) } else { x.len() };
        let tramo = &x[izquierda * SALTO..hasta];
        let audio = NdTensor::from_data([1, tramo.len()], tramo.to_vec());
        let salida = modelo
            .run(
                vec![
                    (nodo("audio"), ValueOrView::from(audio.view())),
                    (nodo("fmin"), limite(46.875).into()),
                    (nodo("fmax"), limite(2093.75).into()),
                ],
                &[nodo("pitch"), nodo("confidence")],
                None,
            )
            .expect("entradas con la forma que pide el modelo");
        let [hz, confianza]: [Vec<f32>; 2] = salida
            .into_iter()
            .map(|v| v.into_tensor::<f32>().expect("salida f32").to_vec())
            .collect::<Vec<_>>()
            .try_into()
            .expect("dos salidas");
        let energia: Vec<f64> = (0..confianza.len())
            .map(|k| tramo.iter().skip(k * SALTO).take(SALTO).map(|v| (*v as f64).powi(2)).sum())
            .collect();
        for k in inicio - izquierda..fin - izquierda {
            let pico = tramo.iter().skip(k * SALTO).take(SALTO).fold(0f32, |m, v| m.max(v.abs()));
            let previa = if k > 0 { energia[k - 1] } else { 0.0 };
            r.t.push(r.t.len() as f64 * SALTO as f64 / 16000.0);
            r.hz.push(hz[k] as f64);
            r.confianza.push(if pico < SILENCIO { 0.0 } else { confianza[k] as f64 });
            r.db.push(20.0 * ((previa + energia[k]) / 512.0).sqrt().max(1e-7).log10());
        }
    }
    r
}

// ---------------------------------------------------------------- notas y ataques

pub const CUADROS_POR_SEGUNDO: f64 = 22050.0 / 256.0;
/// Altura MIDI de la primera columna de las activaciones.
pub const PRIMERA_NOTA: i32 = 21;
pub const NOTAS: usize = 88;

/// Qué tan segura está la red de que suena, o de que empieza, cada una de las 88 notas del piano.
pub struct Activaciones {
    pub nota: Vec<[f32; NOTAS]>,
    pub ataque: Vec<[f32; NOTAS]>,
}

impl Activaciones {
    /// `x`: mono a 22050 Hz.
    pub fn de(x: &[f32], cents: f64) -> Self {
        let modelo = basic_pitch();
        let salidas = ["StatefulPartitionedCall:1", "StatefulPartitionedCall:2"].map(|n| nodo(modelo, n));
        let [nota, ataque] = en_la_440(x, cents, |audio| correr(modelo, audio, salidas));
        Self { nota, ataque }
    }
}

/// Altura MIDI de la primera columna de [`Cuerdas`].
pub const PRIMERA_CUERDA: i32 = 28;
pub const TECLAS_CUERDAS: usize = 61;

/// Lo mismo, de una red entrenada solo con guitarras: limpias, con distorsión y afinadas más grave.
pub struct Cuerdas {
    pub suena: Vec<[f32; TECLAS_CUERDAS]>,
    pub parte: Vec<[f32; TECLAS_CUERDAS]>,
}

impl Cuerdas {
    /// `x`: mono a 22050 Hz.
    pub fn de(x: &[f32], cents: f64) -> Self {
        static MODELO: OnceLock<Model> = OnceLock::new();
        let modelo = MODELO.get_or_init(|| cargar(CUERDAS));
        // parte del mismo espectro que Basic Pitch, ya normalizado
        let oido = basic_pitch();
        let espectro = nodo(oido, ESPECTRO_DE_BASIC_PITCH);
        let salidas = ["suena", "parte"].map(|n| nodo(modelo, n));
        let [suena, parte] = en_la_440(x, cents, |audio| {
            let [espectro] = correr(oido, audio, [espectro]);
            let ventanas = espectro.shape()[0];
            let espectro = espectro.into_shape([ventanas, CUADROS, 309].as_slice());
            correr(modelo, espectro, salidas)
        });
        Self { suena, parte }
    }
}

const ESPECTRO_DE_BASIC_PITCH: &str =
    "model_1/batch_normalization/FusedBatchNormV3;model_1/batch_normalization/FusedBatchNormV33";
const SALTO: usize = 256;
const VENTANA: usize = 43844;
const CUADROS: usize = 172;
/// Cuadros de cada orilla que se botan: ahí la red ve poco contexto.
const BORDE: usize = 15;
const UTIL: usize = CUADROS - 2 * BORDE;

fn basic_pitch() -> &'static Model {
    static MODELO: OnceLock<Model> = OnceLock::new();
    MODELO.get_or_init(|| cargar(BASIC_PITCH))
}

pub fn nodo(modelo: &Model, nombre: &str) -> NodeId {
    modelo.node_id(nombre).expect("nombre fijo del modelo")
}

fn correr<const S: usize>(modelo: &Model, entrada: Tensor<f32>, salidas: [NodeId; S]) -> [Tensor<f32>; S] {
    let entrada = vec![(modelo.input_ids()[0], ValueOrView::from(Value::from(entrada)))];
    let valores = modelo.run(entrada, &salidas, None).expect("entrada con la forma que pide el modelo");
    let valores: Vec<_> = valores.into_iter().map(|v| v.into_tensor::<f32>().expect("salida f32")).collect();
    valores.try_into().unwrap_or_else(|_| unreachable!("una por nodo pedido"))
}

/// Las redes están hechas para La 440 y dejan de oír si la guitarra está 30 o 40 cents corrida, así que
/// primero se le corrige la velocidad.
fn en_la_440<const S: usize, const N: usize>(
    x: &[f32],
    cents: f64,
    red: impl Fn(Tensor<f32>) -> [Tensor<f32>; S],
) -> [Vec<[f32; N]>; S] {
    if cents.abs() <= 6.0 {
        return por_ventanas(x, red);
    }
    let (sube, baja) = fraccion(2f64.powf(cents / 1200.0), 300);
    let cuadros = x.len().div_ceil(SALTO);
    por_ventanas(&remuestrear_razon(x, sube, baja), red).map(|corregida| {
        let cuadro = |k: usize| (k as f64 * sube as f64 / baja as f64).round_ties_even() as usize;
        (0..cuadros).map(|k| corregida[cuadro(k).min(corregida.len() - 1)]).collect()
    })
}

/// Pasa el audio por la red en ventanas que se pisan y junta las partes del medio. Cada salida trae `N`
/// números por cuadro.
fn por_ventanas<const S: usize, const N: usize>(
    x: &[f32],
    red: impl Fn(Tensor<f32>) -> [Tensor<f32>; S],
) -> [Vec<[f32; N]>; S] {
    let total = x.len().div_ceil(SALTO).max(1);
    let mut con_borde = vec![0f32; BORDE * SALTO];
    con_borde.extend_from_slice(x);
    con_borde.resize(con_borde.len() + VENTANA + UTIL * SALTO, 0.0);
    let ventanas: Vec<usize> = (0..total.div_ceil(UTIL)).collect();
    let mut juntas = std::array::from_fn(|_| Vec::with_capacity(total));
    for lote in ventanas.chunks(16) {
        let datos: Vec<f32> =
            lote.iter().flat_map(|v| con_borde[v * UTIL * SALTO..v * UTIL * SALTO + VENTANA].iter().copied()).collect();
        let salidas = red(Tensor::from_data(&[lote.len(), VENTANA, 1], datos));
        for (salida, junta) in salidas.into_iter().zip(&mut juntas) {
            for ventana in salida.to_vec().chunks_exact(CUADROS * N) {
                let util = ventana[BORDE * N..(BORDE + UTIL) * N].chunks_exact(N);
                junta.extend(util.map(|c| <[f32; N]>::try_from(c).expect("N por cuadro")));
            }
        }
    }
    juntas.map(|mut junta| {
        junta.truncate(total);
        junta
    })
}

// ---------------------------------------------------------------- pulso

/// Segundos donde caen los beats, y cuáles de ellos parten un compás.
pub fn pulso(x: &[f32], sr: u32) -> anyhow::Result<(Vec<f64>, Vec<f64>)> {
    let mut oido = BeatThis::from_models(Incluido::de(ESPECTRO), Incluido::de(BEAT_THIS));
    let r = oido.analyze_audio(&remuestrear(x, sr, 22050), 22050)?;
    let segundos = |v: Vec<f32>| v.into_iter().map(f64::from).collect();
    Ok((segundos(r.beats), segundos(r.downbeats)))
}

/// Un modelo cargado desde el binario; `beat-this` solo trae carga desde disco.
struct Incluido {
    modelo: Model,
    entradas: HashMap<String, NodeId>,
}

impl Incluido {
    fn de(bytes: &'static [u8]) -> Self {
        let modelo = cargar(bytes);
        let entradas =
            modelo.input_ids().iter().filter_map(|&id| Some((modelo.node_info(id)?.name()?.to_string(), id))).collect();
        Self { modelo, entradas }
    }
}

impl beat_this::Model for Incluido {
    fn run(&mut self, entradas: &[(&str, &beat_this::Tensor)]) -> anyhow::Result<HashMap<String, beat_this::Tensor>> {
        let valores = entradas
            .iter()
            .map(|(nombre, tensor)| {
                let id = self.entradas.get(*nombre).ok_or_else(|| anyhow!("entrada desconocida: {nombre}"))?;
                Ok((*id, ValueView::from_shape(tensor.shape.as_slice(), tensor.data.as_slice())?.into()))
            })
            .collect::<anyhow::Result<Vec<_>>>()?;
        let ids = self.modelo.output_ids().to_vec();
        let salidas = self.modelo.run(valores, &ids, None)?;
        ids.iter()
            .zip(salidas)
            .map(|(&id, valor)| {
                let nombre = self.modelo.node_info(id).and_then(|n| n.name().map(str::to_string)).unwrap_or_default();
                let tensor = valor.into_tensor::<f32>().ok_or_else(|| anyhow!("la salida {nombre} no es f32"))?;
                let shape = tensor.shape().to_vec();
                Ok((nombre, beat_this::Tensor { shape, data: tensor.into_data() }))
            })
            .collect()
    }
}
