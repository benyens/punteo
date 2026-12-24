//! Leer canciones, escribir WAV y FLAC. Todo es estéreo intercalado a 44100 Hz.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

use anyhow::{Context, anyhow, bail};
use flacenc::bitsink::ByteSink;
use flacenc::component::BitRepr;
use flacenc::error::Verify;
use flacenc::source::MemSource;
use nucleo::{Pulso, SR, clic, remuestrear};
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{CODEC_TYPE_NULL, DecoderOptions};
use symphonia::core::errors::Error;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

pub fn leer(ruta: &Path) -> anyhow::Result<Vec<f32>> {
    let archivo = File::open(ruta).with_context(|| format!("No se pudo abrir {}", ruta.display()))?;
    let mut pista_sugerida = Hint::new();
    if let Some(extension) = ruta.extension().and_then(|e| e.to_str()) {
        pista_sugerida.with_extension(extension);
    }
    let fuente = MediaSourceStream::new(Box::new(archivo), Default::default());
    let sin_errores = FormatOptions { enable_gapless: true, ..Default::default() };
    let mut formato = symphonia::default::get_probe()
        .format(&pista_sugerida, fuente, &sin_errores, &MetadataOptions::default())
        .context("Este archivo no es un audio que sepa leer. Prueba con mp3, m4a, flac o wav.")?
        .format;
    let pista = formato
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
        .context("El archivo no trae audio.")?;
    let id = pista.id;
    let mut decodificador = symphonia::default::get_codecs()
        .make(&pista.codec_params, &DecoderOptions::default())
        .context("El archivo usa un formato de audio que no sé leer.")?;

    let (mut izquierda, mut derecha, mut sr) = (Vec::new(), Vec::new(), SR);
    loop {
        let paquete = match formato.next_packet() {
            Ok(p) => p,
            Err(Error::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(e).context("El archivo se corta a la mitad."),
        };
        if paquete.track_id() != id {
            continue;
        }
        match decodificador.decode(&paquete) {
            Ok(decodificado) => {
                let especificacion = *decodificado.spec();
                sr = especificacion.rate;
                let canales = especificacion.channels.count();
                let mut muestras = SampleBuffer::<f32>::new(decodificado.capacity() as u64, especificacion);
                muestras.copy_interleaved_ref(decodificado);
                for cuadro in muestras.samples().chunks_exact(canales) {
                    izquierda.push(cuadro[0]);
                    derecha.push(cuadro[1.min(canales - 1)]);
                }
            }
            // un paquete dañado se salta, como hace cualquier reproductor
            Err(Error::DecodeError(_)) => {}
            Err(e) => return Err(e).context("No se pudo decodificar el audio."),
        }
    }
    if izquierda.is_empty() {
        bail!("El archivo no trae audio.");
    }
    let (izquierda, derecha) = (remuestrear(&izquierda, sr, SR), remuestrear(&derecha, sr, SR));
    Ok(izquierda.into_iter().zip(derecha).flat_map(|(i, d)| [i, d]).collect())
}

pub fn a_mono(estereo: &[f32]) -> Vec<f32> {
    estereo.chunks_exact(2).map(|c| (c[0] + c[1]) / 2.0).collect()
}

const CABECERA: u64 = 44;

/// Escribe en `destino` lo mismo que hay en `base` más una guitarra desde el segundo `desde`, a un volumen que
/// se oiga por encima sin tapar. `base` tiene que venir de [`escribir_wav`].
pub fn sumar_guitarra(base: &Path, destino: &Path, guitarra: &[f32], desde: f64) -> std::io::Result<()> {
    let mut wav = copiar(base, destino)?;
    let fondo = leer_desde(&mut wav, desde, guitarra.len())?;
    let suena: Vec<f32> = guitarra.iter().copied().filter(|v| v.abs() > 1e-3).collect();
    let ganancia = volumen(&fondo).clamp(0.06, 0.3) / volumen(&suena).max(1e-3);
    sumar(&mut wav, desde, guitarra, ganancia)
}

/// Lo mismo que `base` con un clic en cada beat, más agudo donde parte el compás.
pub fn sumar_metronomo(base: &Path, destino: &Path, pulso: &Pulso) -> std::io::Result<()> {
    let mut wav = copiar(base, destino)?;
    let clics = [clic(false), clic(true)];
    let mut fondo = Vec::new();
    for beat in &pulso.beats {
        fondo.extend(leer_desde(&mut wav, *beat, clics[0].len())?);
    }
    let ganancia = (3.0 * volumen(&fondo)).clamp(0.2, 0.6);
    for (i, beat) in pulso.beats.iter().enumerate() {
        sumar(&mut wav, *beat, &clics[usize::from(pulso.unos.contains(&i))], ganancia)?;
    }
    Ok(())
}

fn copiar(base: &Path, destino: &Path) -> std::io::Result<File> {
    std::fs::copy(base, destino)?;
    File::options().read(true).write(true).open(destino)
}

fn volumen(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

/// Muestras intercaladas de un WAV, hasta `cuadros` por canal o hasta donde alcance.
fn leer_desde(wav: &mut File, segundo: f64, cuadros: usize) -> std::io::Result<Vec<f32>> {
    ir_a(wav, segundo)?;
    let mut bytes = Vec::new();
    wav.take(cuadros as u64 * 4).read_to_end(&mut bytes)?;
    Ok(bytes.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32767.0).collect())
}

fn ir_a(wav: &mut File, segundo: f64) -> std::io::Result<u64> {
    wav.seek(SeekFrom::Start(CABECERA + (segundo.max(0.0) * SR as f64) as u64 * 4))
}

fn sumar(wav: &mut File, desde: f64, mono: &[f32], ganancia: f32) -> std::io::Result<()> {
    // lo que se pasa del tope se dobla en vez de cortarse
    let sin_pasarse =
        |v: f32| if v.abs() < 0.8 { v } else { v.signum() * (0.8 + 0.2 * ((v.abs() - 0.8) / 0.2).tanh()) };
    let fondo = leer_desde(wav, desde, mono.len())?;
    let suma = fondo.iter().enumerate().map(|(i, v)| sin_pasarse(v + ganancia * mono[i / 2]));
    let bytes = a_16_bits(suma);
    ir_a(wav, desde)?;
    wav.write_all(&bytes)
}

fn a_16_bits(x: impl Iterator<Item = f32>) -> Vec<u8> {
    x.flat_map(|v| en_16_bits(v).to_le_bytes()).collect()
}

fn en_16_bits(v: f32) -> i16 {
    (v.clamp(-1.0, 1.0) * 32767.0) as i16
}

/// Lo mismo que [`escribir_wav`] en mucho menos espacio.
pub fn escribir_flac(ruta: &Path, estereo: &[f32]) -> anyhow::Result<()> {
    let config = flacenc::config::Encoder::default().into_verified().map_err(|(_, e)| anyhow!("{e}"))?;
    let muestras: Vec<i32> = estereo.iter().map(|v| en_16_bits(*v).into()).collect();
    let fuente = MemSource::from_samples(&muestras, 2, 16, SR as usize);
    let mut flac =
        flacenc::encode_with_fixed_block_size(&config, fuente, config.block_size).map_err(|e| anyhow!("{e}"))?;
    // flacenc anota ahí el largo del último bloque, que no cuenta, y así symphonia no lo abre
    flac.stream_info_mut().set_block_sizes(config.block_size, config.block_size)?;
    let mut bytes = ByteSink::new();
    flac.write(&mut bytes).map_err(|e| anyhow!("{e}"))?;
    Ok(std::fs::write(ruta, bytes.as_slice())?)
}

/// WAV de 16 bits.
pub fn escribir_wav(ruta: &Path, estereo: &[f32]) -> std::io::Result<()> {
    let datos = estereo.len() as u32 * 2;
    let mut bytes = Vec::with_capacity(CABECERA as usize + datos as usize);
    bytes.extend(b"RIFF");
    bytes.extend((36 + datos).to_le_bytes());
    bytes.extend(b"WAVEfmt ");
    bytes.extend(16u32.to_le_bytes());
    bytes.extend(1u16.to_le_bytes()); // PCM
    bytes.extend(2u16.to_le_bytes());
    bytes.extend(SR.to_le_bytes());
    bytes.extend((SR * 4).to_le_bytes());
    bytes.extend(4u16.to_le_bytes());
    bytes.extend(16u16.to_le_bytes());
    bytes.extend(b"data");
    bytes.extend(datos.to_le_bytes());
    bytes.extend(a_16_bits(estereo.iter().copied()));
    std::fs::write(ruta, bytes)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn lo_que_escribe_lo_vuelve_a_leer() {
        let dir = tempfile::tempdir().unwrap();
        let (wav, flac) = (dir.path().join("ida y vuelta.wav"), dir.path().join("ida y vuelta.flac"));
        // más de un bloque de FLAC, y sin terminar justo en uno
        let audio: Vec<f32> = (0..20_002).map(|i| (i as f32 * 0.01).sin() * 0.8).collect();
        escribir_wav(&wav, &audio).unwrap();
        escribir_flac(&flac, &audio).unwrap();
        let leido = leer(&wav).unwrap();
        assert_eq!(leido.len(), audio.len());
        assert!(leido.iter().zip(&audio).all(|(a, b)| (a - b).abs() < 1e-3));
        assert!(leer(&flac).unwrap() == leido);
        assert!(flac.metadata().unwrap().len() < wav.metadata().unwrap().len() / 2);
    }

    #[test]
    fn la_guitarra_se_suma_solo_en_su_lugar() {
        let dir = tempfile::tempdir().unwrap();
        let (base, destino) = (dir.path().join("base.wav"), dir.path().join("sumado.wav"));
        let segundo = SR as usize * 2;
        escribir_wav(&base, &vec![0.1; 3 * segundo]).unwrap();
        let guitarra: Vec<f32> = (0..SR).map(|i| (i as f32 * 0.05).sin()).collect();
        sumar_guitarra(&base, &destino, &guitarra, 1.0).unwrap();
        let (antes, despues) = (leer(&base).unwrap(), leer(&destino).unwrap());
        assert_eq!(antes.len(), despues.len());
        let cambia = |desde: usize| (desde..desde + segundo).any(|i| (antes[i] - despues[i]).abs() > 0.02);
        assert_eq!([0, segundo, 2 * segundo].map(cambia), [false, true, false]);
        // y si la frase se sale del final, no alarga la canción
        sumar_guitarra(&base, &destino, &guitarra, 2.5).unwrap();
        assert_eq!(leer(&destino).unwrap().len(), antes.len());
    }

    #[test]
    fn el_metronomo_suena_en_cada_beat() {
        let dir = tempfile::tempdir().unwrap();
        let (base, destino) = (dir.path().join("base.wav"), dir.path().join("sumado.wav"));
        escribir_wav(&base, &vec![0.0; 3 * SR as usize * 2]).unwrap();
        let pulso = Pulso { beats: vec![-0.1, 0.5, 1.0, 1.7, 2.99, 3.5], unos: vec![0, 2], bpm: 100.0 };
        sumar_metronomo(&base, &destino, &pulso).unwrap();
        let con = leer(&destino).unwrap();
        assert_eq!(con.len(), 3 * SR as usize * 2);
        let suena = |t: f64| {
            let i = (t * SR as f64) as usize * 2;
            volumen(&con[i..(i + 1000).min(con.len())]) > 0.02
        };
        assert_eq!([0.5, 1.0, 1.7, 2.99].map(suena), [true; 4]);
        assert_eq!([0.45, 0.9, 1.4, 2.5].map(suena), [false; 4]);
    }

    #[test]
    fn un_archivo_que_no_es_audio_se_explica() {
        let dir = tempfile::tempdir().unwrap();
        let ruta = dir.path().join("carta.mp3");
        std::fs::write(&ruta, "esto no es una canción".repeat(50)).unwrap();
        assert!(!leer(&ruta).unwrap_err().to_string().is_empty());
    }
}
