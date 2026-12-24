//! Las tres redes que escuchan: altura (SwiftF0), notas y ataques (Basic Pitch) y pulso (Beat This!).
//! Van dentro del binario, así que cargarlas no puede fallar por un archivo perdido.

use std::collections::HashMap;
use std::sync::OnceLock;

use anyhow::anyhow;
use beat_this::BeatThis;
use rten::{Model, NodeId, ValueOrView, ValueView};
use rten_tensor::NdTensor;
use rten_tensor::prelude::*;

use crate::senal::{fraccion, remuestrear, remuestrear_razon};

static BASIC_PITCH: &[u8] = include_bytes!("../modelos/basic_pitch.onnx");
static SWIFT_F0: &[u8] = include_bytes!("../modelos/swift_f0.onnx");
static ESPECTRO: &[u8] = include_bytes!("../modelos/mel_spectrogram.onnx");
static BEAT_THIS: &[u8] = include_bytes!("../modelos/beat_this_small.onnx");

fn cargar(bytes: &'static [u8]) -> Model {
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
    /// `x`: mono a 22050 Hz. La red está hecha para La 440 y deja de oír si la guitarra está 30 o 40
    /// cents corrida, así que primero se le corrige la velocidad.
    pub fn de(x: &[f32], cents: f64) -> Self {
        if cents.abs() <= 6.0 {
            return Self::sin_corregir(x);
        }
        let (sube, baja) = fraccion(2f64.powf(cents / 1200.0), 300);
        let corregida = Self::sin_corregir(&remuestrear_razon(x, sube, baja));
        let cuadro = |k: usize| {
            ((k as f64 * sube as f64 / baja as f64).round_ties_even() as usize).min(corregida.nota.len() - 1)
        };
        let cuadros = x.len().div_ceil(256);
        Self {
            nota: (0..cuadros).map(|k| corregida.nota[cuadro(k)]).collect(),
            ataque: (0..cuadros).map(|k| corregida.ataque[cuadro(k)]).collect(),
        }
    }

    fn sin_corregir(x: &[f32]) -> Self {
        const SALTO: usize = 256;
        const VENTANA: usize = 43844;
        const CUADROS: usize = 172;
        const BORDE: usize = 15; // cuadros de cada orilla que se botan: ahí la red ve poco contexto
        const UTIL: usize = CUADROS - 2 * BORDE;
        static MODELO: OnceLock<Model> = OnceLock::new();
        let modelo = MODELO.get_or_init(|| cargar(BASIC_PITCH));
        let salidas = ["StatefulPartitionedCall:1", "StatefulPartitionedCall:2"]
            .map(|n| modelo.node_id(n).expect("nombre fijo del modelo"));

        let total = x.len().div_ceil(SALTO).max(1);
        let mut con_borde = vec![0f32; BORDE * SALTO];
        con_borde.extend_from_slice(x);
        con_borde.resize(con_borde.len() + VENTANA + UTIL * SALTO, 0.0);
        let ventanas: Vec<usize> = (0..total.div_ceil(UTIL)).collect();
        let mut r = Self { nota: Vec::with_capacity(total), ataque: Vec::with_capacity(total) };
        for lote in ventanas.chunks(16) {
            let datos: Vec<f32> = lote
                .iter()
                .flat_map(|v| con_borde[v * UTIL * SALTO..v * UTIL * SALTO + VENTANA].iter().copied())
                .collect();
            let entrada = NdTensor::from_data([lote.len(), VENTANA, 1], datos);
            let salida = modelo
                .run(vec![(modelo.input_ids()[0], ValueOrView::from(entrada.view()))], &salidas, None)
                .expect("entrada con la forma que pide el modelo");
            for (valor, destino) in salida.into_iter().zip([&mut r.nota, &mut r.ataque]) {
                let datos = valor.into_tensor::<f32>().expect("salida f32").to_vec();
                for ventana in datos.chunks_exact(CUADROS * NOTAS) {
                    destino.extend(
                        ventana[BORDE * NOTAS..(BORDE + UTIL) * NOTAS]
                            .chunks_exact(NOTAS)
                            .map(|c| <[f32; NOTAS]>::try_from(c).expect("88 notas")),
                    );
                }
            }
        }
        r.nota.truncate(total);
        r.ataque.truncate(total);
        r
    }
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
