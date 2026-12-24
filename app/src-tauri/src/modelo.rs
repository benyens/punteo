//! El modelo de separación. Pesa 188 MB, así que se baja la primera vez en vez de venir en la app.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, ensure};
use sha2::{Digest, Sha256};

const URL: &str =
    "https://huggingface.co/FractalSurfer/BS-RoFormer-SW-6stem/resolve/main/gguf/BS-RoFormer-SW-6stem-q8_0.gguf";
const SHA256: &str = "e4c53c3389c4426bf8b6cdbcc4e3d7d813323ef8a3e4f1f157084b71960bdf63";
const LARGO: u64 = 188_130_912;

/// La ruta del modelo, bajándolo si hace falta. `avance` recibe el porcentaje.
pub fn obtener(carpeta: &Path, avance: impl Fn(u32)) -> anyhow::Result<PathBuf> {
    // para desarrollo: un modelo propio, sin bajar nada
    if let Some(propio) = std::env::var_os("PUNTEO_MODELO") {
        return Ok(propio.into());
    }
    let listo = carpeta.join("bs-roformer-sw-q8_0.gguf");
    if listo.exists() {
        return Ok(listo);
    }
    std::fs::create_dir_all(carpeta)?;
    let a_medias = listo.with_extension("bajando");
    let mut respuesta =
        ureq::get(URL).call().context("No se pudo bajar el modelo. Revisa tu conexión y prueba de nuevo.")?;
    let mut origen = respuesta.body_mut().with_config().limit(2 * LARGO).reader();
    let mut destino = std::fs::File::create(&a_medias)?;
    let (mut huella, mut bajado, mut bloque) = (Sha256::new(), 0u64, vec![0u8; 1 << 20]);
    loop {
        let n = origen.read(&mut bloque).context("Se cortó la descarga del modelo. Prueba de nuevo.")?;
        if n == 0 {
            break;
        }
        huella.update(&bloque[..n]);
        destino.write_all(&bloque[..n])?;
        bajado += n as u64;
        avance((bajado * 100 / LARGO).min(100) as u32);
    }
    let huella: String = huella.finalize().iter().map(|b| format!("{b:02x}")).collect();
    ensure!(huella == SHA256, "El modelo llegó dañado o no es el esperado. Prueba de nuevo.");
    // solo toma su nombre definitivo si llegó completo
    std::fs::rename(a_medias, &listo)?;
    Ok(listo)
}
