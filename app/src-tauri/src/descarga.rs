//! Bajar un archivo sabiendo de antemano su huella.

use std::io::{Read, Write};
use std::path::Path;

use anyhow::{Context, ensure};
use sha2::{Digest, Sha256};

/// Deja el archivo en `destino` solo si llega completo. `que` lo nombra en los errores y `avance` recibe el porcentaje.
pub fn bajar(url: &str, sha256: &str, destino: &Path, que: &str, avance: impl Fn(u32)) -> anyhow::Result<()> {
    let mut respuesta = ureq::get(url)
        .call()
        .with_context(|| format!("No se pudo bajar {que}. Revisa tu conexión y prueba de nuevo."))?;
    let largo = respuesta.body().content_length().unwrap_or(u64::MAX);
    if let Some(carpeta) = destino.parent() {
        std::fs::create_dir_all(carpeta)?;
    }
    let a_medias = destino.with_extension("bajando");
    let mut origen = respuesta.body_mut().with_config().limit(1 << 30).reader();
    let mut archivo = std::fs::File::create(&a_medias)?;
    let (mut huella, mut bajado, mut bloque) = (Sha256::new(), 0u64, vec![0u8; 1 << 20]);
    loop {
        let n = origen.read(&mut bloque).with_context(|| format!("Se cortó la descarga de {que}. Prueba de nuevo."))?;
        if n == 0 {
            break;
        }
        huella.update(&bloque[..n]);
        archivo.write_all(&bloque[..n])?;
        bajado += n as u64;
        avance((bajado.saturating_mul(100) / largo).min(100) as u32);
    }
    // en Windows no se puede renombrar mientras está abierto
    drop(archivo);
    let huella: String = huella.finalize().iter().map(|b| format!("{b:02x}")).collect();
    ensure!(huella == sha256, "La descarga de {que} llegó dañada. Prueba de nuevo.");
    std::fs::rename(a_medias, destino)?;
    Ok(())
}

#[cfg(test)]
mod pruebas {
    use std::net::TcpListener;

    use super::*;

    fn servir(cuerpo: &'static str) -> String {
        let puerta = TcpListener::bind("127.0.0.1:0").unwrap();
        let direccion = format!("http://{}/archivo", puerta.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut visita, _) = puerta.accept().unwrap();
            let _ = visita.read(&mut [0; 4096]);
            write!(visita, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{cuerpo}", cuerpo.len()).unwrap();
        });
        direccion
    }

    #[test]
    fn solo_queda_si_llega_lo_que_se_esperaba() {
        let carpeta = tempfile::tempdir().unwrap();
        let destino = carpeta.path().join("nueva/archivo.exe");
        let hola = "b221d9dbb083a7f33428d7c2a3c3198ae925614d70210e28716ccaa7cd4ddb79";
        let error = bajar(&servir("chao"), hola, &destino, "la prueba", |_| {}).unwrap_err();
        assert!(error.to_string().contains("dañada") && !destino.exists());
        bajar(&servir("hola"), hola, &destino, "la prueba", |p| assert_eq!(p, 100)).unwrap();
        assert_eq!(std::fs::read_to_string(destino).unwrap(), "hola");
    }
}
