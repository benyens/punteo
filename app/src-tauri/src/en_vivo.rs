//! La guitarra en vivo: abre una entrada de audio y avisa a medida que suenan los pasos que se esperan.
//!
//! La tarjeta de sonido entrega el audio en un hilo que no puede atrasarse, así que ahí solo se copia. Oír y avisar
//! pasa en otro, que vive mientras exista el [`EnVivo`].

use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;

use anyhow::Context;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{BufferSize, Device, ErrorKind, FromSample, SampleFormat, SizedSample, Stream, SupportedBufferSize};
use nucleo::{Oido, Oyente};
use serde::{Deserialize, Serialize};

/// Una entrada de audio del computador.
#[derive(Clone, Debug, Serialize)]
pub struct Entrada {
    id: String,
    nombre: String,
    /// La que el sistema usa si no se elige otra.
    principal: bool,
}

/// Lo que hay que tocar: las alturas MIDI de cada paso, en orden. Después del último viene el primero.
#[derive(Clone, Debug, Deserialize)]
pub struct Practica {
    /// Vuelve en cada aviso, para que la ventana ignore los de una práctica anterior.
    serie: u32,
    pasos: Vec<Vec<f64>>,
    desde: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "tipo", rename_all = "lowercase")]
pub enum Aviso {
    /// El volumen que llega, de 0 a 1.
    Nivel { valor: f64 },
    /// Sonó el paso que se esperaba; ya se está esperando el siguiente.
    Acierto { serie: u32, paso: usize },
    /// Sonó otra nota.
    Otra { serie: u32, nota: i32 },
    /// La entrada dejó de funcionar.
    Corte,
}

pub struct EnVivo {
    /// La entrada pedida; `None` es la principal.
    pub entrada: Option<String>,
    practicas: Sender<Practica>,
}

pub fn entradas() -> anyhow::Result<Vec<Entrada>> {
    let host = cpal::default_host();
    let principal = host.default_input_device().and_then(|d| d.id().ok());
    let halladas = host.input_devices().context("No se pudieron ver las entradas de audio")?;
    Ok(halladas
        .filter_map(|d| {
            let id = d.id().ok()?;
            let nombre = d.description().ok()?.name().into();
            Some(Entrada { principal: principal.as_ref() == Some(&id), id: id.to_string(), nombre })
        })
        .collect())
}

impl EnVivo {
    /// Deja de escuchar cuando se suelta.
    pub fn abrir(entrada: Option<String>, avisar: impl Fn(Aviso) + Send + 'static) -> anyhow::Result<Self> {
        let (practicas, por_practicar) = channel();
        let (abierta, espera) = channel();
        let pedida = entrada.clone();
        std::thread::spawn(move || {
            let (bloques, llegan) = channel();
            // el flujo tiene que vivir en el hilo que lo abre
            match conectar(pedida.as_deref(), bloques) {
                Ok((_flujo, sr, canales)) => {
                    let _ = abierta.send(Ok(()));
                    escuchar(&llegan, &por_practicar, sr, canales, avisar);
                }
                Err(e) => drop(abierta.send(Err(e))),
            }
        });
        espera.recv().context("La entrada de audio no respondió.")??;
        Ok(Self { entrada, practicas })
    }

    /// `false` si la entrada se cortó y hay que abrirla de nuevo.
    pub fn practicar(&self, practica: Practica) -> bool {
        self.practicas.send(practica).is_ok()
    }
}

fn conectar(entrada: Option<&str>, bloques: Sender<Vec<f32>>) -> anyhow::Result<(Stream, u32, usize)> {
    let host = cpal::default_host();
    let aparato = match entrada {
        Some(id) => {
            id.parse().ok().and_then(|id| host.device_by_id(&id)).context("Esa entrada ya no está conectada.")?
        }
        None => host.default_input_device().context("Este computador no tiene una entrada de audio.")?,
    };
    let ofrece = aparato.default_input_config().map_err(en_palabras)?;
    let mut config = ofrece.config();
    // bloques de unos 5 ms donde se pueda; si no, los que use el sistema
    if let SupportedBufferSize::Range { min, max } = *ofrece.buffer_size() {
        config.buffer_size = BufferSize::Fixed(256.clamp(min, max));
    }
    let flujo = match ofrece.sample_format() {
        SampleFormat::F32 => flujo::<f32>(&aparato, config, bloques),
        SampleFormat::I16 => flujo::<i16>(&aparato, config, bloques),
        SampleFormat::I24 => flujo::<cpal::I24>(&aparato, config, bloques),
        SampleFormat::I32 => flujo::<i32>(&aparato, config, bloques),
        otro => anyhow::bail!("Esta entrada entrega el audio en un formato que no sé leer ({otro})."),
    }?;
    flujo.play().map_err(en_palabras)?;
    Ok((flujo, config.sample_rate, config.channels as usize))
}

fn flujo<T: SizedSample>(
    aparato: &Device,
    config: cpal::StreamConfig,
    bloques: Sender<Vec<f32>>,
) -> anyhow::Result<Stream>
where
    f32: FromSample<T>,
{
    let mut bloques = Some(bloques);
    let (cortar, corte) = channel::<()>();
    aparato
        .build_input_stream(
            config,
            move |datos: &[T], _: &_| {
                // al soltar el emisor, el hilo que oye se entera del corte
                if corte.try_recv().is_ok() {
                    bloques = None;
                }
                if let Some(bloques) = &bloques {
                    let _ = bloques.send(datos.iter().map(|v| f32::from_sample_(*v)).collect());
                }
            },
            move |error: cpal::Error| {
                if error.kind() == ErrorKind::DeviceNotAvailable {
                    let _ = cortar.send(());
                }
            },
            None,
        )
        .map_err(en_palabras)
}

fn en_palabras(error: cpal::Error) -> anyhow::Error {
    anyhow::anyhow!(match error.kind() {
        ErrorKind::DeviceBusy => "Otro programa está usando esa entrada de audio.".into(),
        ErrorKind::DeviceNotAvailable => "Esa entrada ya no está conectada.".into(),
        _ => format!("No se pudo abrir la entrada de audio. Revisa que la app tenga permiso de micrófono. ({error})"),
    })
}

/// Hasta que se suelte `practicas` o se corte el audio.
fn escuchar(
    bloques: &Receiver<Vec<f32>>,
    practicas: &Receiver<Practica>,
    sr: u32,
    canales: usize,
    avisar: impl Fn(Aviso),
) {
    const ENTRE_NIVELES: f64 = 0.06;
    /// Sin audio por este rato, la entrada murió aunque nadie lo haya dicho.
    const CORTE: Duration = Duration::from_secs(3);
    let mut oyente = Oyente::nuevo(sr);
    let mut canal = Canal::de(canales);
    let mut practica = Practica { serie: 0, pasos: Vec::new(), desde: 0 };
    let mut desde_el_nivel = 0;
    loop {
        let bloque = match bloques.recv_timeout(CORTE) {
            Ok(b) => canal.elegir(&b),
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => return avisar(Aviso::Corte),
        };
        loop {
            match practicas.try_recv() {
                Ok(nueva) => {
                    practica = nueva;
                    oyente.esperar(practica.pasos.get(practica.desde).map_or(&[], |p| p));
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => return,
            }
        }
        match oyente.oir(&bloque) {
            Some(Oido::Acierto) => {
                avisar(Aviso::Acierto { serie: practica.serie, paso: practica.desde });
                practica.desde = (practica.desde + 1) % practica.pasos.len();
                oyente.esperar(&practica.pasos[practica.desde]);
            }
            Some(Oido::Otra(nota)) => avisar(Aviso::Otra { serie: practica.serie, nota }),
            None => {}
        }
        desde_el_nivel += bloque.len();
        if desde_el_nivel as f64 > ENTRE_NIVELES * sr as f64 {
            desde_el_nivel = 0;
            avisar(Aviso::Nivel { valor: oyente.nivel() });
        }
    }
}

/// De una interfaz con varios canales, se queda con el que trae la guitarra: el que más suena.
struct Canal {
    energias: Vec<f32>,
    elegido: usize,
}

impl Canal {
    fn de(canales: usize) -> Self {
        Self { energias: vec![0.0; canales.max(1)], elegido: 0 }
    }

    fn elegir(&mut self, intercalado: &[f32]) -> Vec<f32> {
        let canales = self.energias.len();
        for (c, energia) in self.energias.iter_mut().enumerate() {
            let ahora: f32 = intercalado.iter().skip(c).step_by(canales).map(|v| v * v).sum();
            *energia = 0.99 * *energia + ahora;
        }
        // solo cambia si el otro suena bastante más, para no saltar por ruido
        let mas_fuerte = (0..canales).max_by(|&a, &b| self.energias[a].total_cmp(&self.energias[b])).unwrap_or(0);
        if self.energias[mas_fuerte] > 4.0 * self.energias[self.elegido] {
            self.elegido = mas_fuerte;
        }
        intercalado.iter().skip(self.elegido).step_by(canales).copied().collect()
    }
}

#[cfg(test)]
mod pruebas {
    use std::cell::RefCell;

    use nucleo::{Nota, SR, sonar};

    use super::*;

    /// Estéreo con la guitarra en el segundo canal, como en una interfaz con el instrumento en la entrada 2.
    fn por_el_segundo_canal(mono: &[f32]) -> Vec<Vec<f32>> {
        mono.chunks(256).map(|b| b.iter().flat_map(|v| [0.0002, *v]).collect()).collect()
    }

    fn practicar(alturas_tocadas: &[i32], pasos: Vec<Vec<f64>>, desde: usize) -> Vec<Aviso> {
        let tocadas: Vec<Nota> = alturas_tocadas
            .iter()
            .enumerate()
            .map(|(i, m)| Nota::nueva(0.2 + 0.4 * i as f64, 0.58 + 0.4 * i as f64, *m))
            .collect();
        let audio = sonar(&tocadas, 0.0, 0.4 + 0.4 * tocadas.len() as f64);
        let (bloques, llegan) = channel();
        let (practicas, por_practicar) = channel();
        practicas.send(Practica { serie: 7, pasos, desde }).unwrap();
        por_el_segundo_canal(&audio).into_iter().for_each(|b| bloques.send(b).unwrap());
        drop(bloques);
        let avisos = RefCell::new(Vec::new());
        escuchar(&llegan, &por_practicar, SR, 2, |a| avisos.borrow_mut().push(a));
        let mut avisos = avisos.into_inner();
        assert!(avisos.iter().any(|a| matches!(a, Aviso::Nivel { valor } if *valor > 0.05)));
        assert_eq!(avisos.pop(), Some(Aviso::Corte), "al desconectarse, avisa");
        avisos.retain(|a| !matches!(a, Aviso::Nivel { .. }));
        avisos
    }

    #[test]
    fn avanza_con_cada_nota_y_vuelve_al_principio() {
        let pasos = vec![vec![60.0], vec![63.0], vec![67.0]];
        let acierto = |paso| Aviso::Acierto { serie: 7, paso };
        assert_eq!(practicar(&[60, 63, 67, 60], pasos, 0), [acierto(0), acierto(1), acierto(2), acierto(0)]);
    }

    #[test]
    fn no_avanza_hasta_que_suena_la_que_es() {
        let pasos = vec![vec![60.0], vec![63.0], vec![67.0]];
        let avisos = practicar(&[65, 63, 63, 67], pasos, 1);
        let acierto = |paso| Aviso::Acierto { serie: 7, paso };
        let otra = |nota| Aviso::Otra { serie: 7, nota };
        assert_eq!(avisos, [otra(65), acierto(1), otra(63), acierto(2)]);
    }
}
