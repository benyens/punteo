//! El modelo de separación. Pesa 188 MB, así que se baja la primera vez en vez de venir en la app.

use std::path::{Path, PathBuf};

use crate::descarga;

const URL: &str =
    "https://huggingface.co/FractalSurfer/BS-RoFormer-SW-6stem/resolve/main/gguf/BS-RoFormer-SW-6stem-q8_0.gguf";
const SHA256: &str = "e4c53c3389c4426bf8b6cdbcc4e3d7d813323ef8a3e4f1f157084b71960bdf63";

/// La ruta del modelo, bajándolo si hace falta. `avance` recibe el porcentaje.
pub fn obtener(carpeta: &Path, avance: impl Fn(u32)) -> anyhow::Result<PathBuf> {
    // para desarrollo: un modelo propio, sin bajar nada
    if let Some(propio) = std::env::var_os("PUNTEO_MODELO") {
        return Ok(propio.into());
    }
    let listo = carpeta.join("bs-roformer-sw-q8_0.gguf");
    if !listo.exists() {
        descarga::bajar(URL, SHA256, &listo, "el modelo", avance)?;
    }
    Ok(listo)
}
