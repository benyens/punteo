//! Pasar a la última versión. Cada cambio que entra a `main` publica una en GitHub, con un `version.json` que dice
//! cuál es y la huella de sus archivos (`.github/workflows/apps.yml`).

use std::path::Path;
use std::time::Duration;

use anyhow::Context;
use semver::Version;
use serde::Deserialize;

use crate::descarga;

const PUBLICADAS: &str = "https://github.com/benyens/punteo/releases";

#[derive(Deserialize)]
struct Publicada {
    version: Version,
    windows: Archivo,
    mac: Archivo,
}

#[derive(Deserialize)]
struct Archivo {
    nombre: String,
    sha256: String,
}

impl Publicada {
    fn ultima() -> anyhow::Result<Self> {
        let texto = ureq::get(format!("{PUBLICADAS}/latest/download/version.json"))
            .config()
            .timeout_global(Some(Duration::from_secs(20)))
            .build()
            .call()?
            .body_mut()
            .read_to_string()?;
        Ok(serde_json::from_str(&texto)?)
    }
}

/// La última versión, si es más nueva que `esta`. Sin conexión no hay nada que avisar.
pub fn hay_nueva(esta: &Version) -> Option<Version> {
    Publicada::ultima().ok().map(|p| p.version).filter(|version| version > esta)
}

/// Baja la última versión a `carpeta` y la pone en el lugar de esta. Al volver hay que cerrar la app: la nueva se abre
/// sola.
pub fn instalar(carpeta: &Path, avance: impl Fn(u32)) -> anyhow::Result<()> {
    let Publicada { version, windows, mac } = Publicada::ultima()
        .context("No se pudo ver cuál es la última versión. Revisa tu conexión y prueba de nuevo.")?;
    let Archivo { nombre, sha256 } = if cfg!(windows) { windows } else { mac };
    let bajado = carpeta.join(&nombre);
    let url = format!("{PUBLICADAS}/download/v{version}/{nombre}");
    descarga::bajar(&url, &sha256, &bajado, "la versión nueva", avance)?;
    reemplazar(&bajado)
}

#[cfg(windows)]
fn reemplazar(instalador: &Path) -> anyhow::Result<()> {
    // sin preguntas (/P), encima de la que hay (/UPDATE) y abriéndola al terminar (/R)
    std::process::Command::new(instalador)
        .args(["/P", "/UPDATE", "/R"])
        .spawn()
        .context("No se pudo abrir el instalador de la versión nueva.")?;
    Ok(())
}

#[cfg(not(windows))]
fn reemplazar(paquete: &Path) -> anyhow::Result<()> {
    // Punteo.app/Contents/MacOS/punteo
    let programa = std::env::current_exe()?;
    let app = programa.ancestors().nth(3).filter(|app| app.extension().is_some_and(|e| e == "app"));
    let app = app.context("Esta copia no se instaló como app, así que no se puede actualizar sola.")?;
    cambiar_app(app, paquete).context(
        "No se pudo reemplazar la app. Muévela a la carpeta Aplicaciones, ábrela desde ahí y prueba de nuevo.",
    )?;
    std::process::Command::new("/usr/bin/open").arg("-n").arg(app).spawn()?;
    Ok(())
}

/// Pone en `app` la que viene en `paquete`. Si algo falla queda la que estaba.
#[cfg(not(windows))]
fn cambiar_app(app: &Path, paquete: &Path) -> anyhow::Result<()> {
    // al lado, para que mover sea solo cambiar de nombre
    let al_lado = app.with_extension("actualizando");
    let _ = std::fs::remove_dir_all(&al_lado);
    std::fs::create_dir(&al_lado)?;
    let cambio = (|| {
        let estado = std::process::Command::new("tar").arg("-xzf").arg(paquete).arg("-C").arg(&al_lado).status()?;
        anyhow::ensure!(estado.success(), "El paquete no se pudo abrir.");
        let (nueva, vieja) = (al_lado.join("Punteo.app"), al_lado.join("vieja.app"));
        anyhow::ensure!(nueva.join("Contents").is_dir(), "El paquete no trae la app.");
        std::fs::rename(app, &vieja)?;
        std::fs::rename(&nueva, app).inspect_err(|_| {
            let _ = std::fs::rename(&vieja, app);
        })?;
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&al_lado);
    cambio
}

#[cfg(all(test, not(windows)))]
mod pruebas {
    use std::fs;
    use std::process::Command;

    use super::*;

    fn app(carpeta: &Path, dice: &str) {
        fs::create_dir_all(carpeta.join("Contents/MacOS")).unwrap();
        fs::write(carpeta.join("Contents/MacOS/punteo"), dice).unwrap();
    }

    #[test]
    fn cambia_la_app_entera_o_deja_la_que_estaba() {
        let carpeta = tempfile::tempdir().unwrap();
        let instalada = carpeta.path().join("Mis Apps/Punteo.app");
        app(&instalada, "vieja");
        fs::write(instalada.join("Contents/sobra"), "").unwrap();
        let dice = || fs::read_to_string(instalada.join("Contents/MacOS/punteo")).unwrap();

        let paquete = carpeta.path().join("Punteo-mac.tar.gz");
        fs::write(&paquete, "esto no es un paquete").unwrap();
        assert!(cambiar_app(&instalada, &paquete).is_err());
        assert_eq!(dice(), "vieja");

        app(&carpeta.path().join("Punteo.app"), "nueva");
        Command::new("tar").arg("-czf").arg(&paquete).arg("-C").arg(carpeta.path()).arg("Punteo.app").status().unwrap();
        cambiar_app(&instalada, &paquete).unwrap();
        assert_eq!(dice(), "nueva");
        assert!(!instalada.join("Contents/sobra").exists());
        assert_eq!(fs::read_dir(instalada.parent().unwrap()).unwrap().count(), 1, "no deja nada al lado");
    }

    #[test]
    fn entiende_lo_que_publica_github() {
        let publicada = r#"{ "version": "0.3.12",
            "windows": { "nombre": "Punteo-windows.exe", "sha256": "ab" },
            "mac": { "nombre": "Punteo-mac.tar.gz", "sha256": "cd" } }"#;
        let Publicada { version, .. } = serde_json::from_str(publicada).unwrap();
        assert!(version > Version::new(0, 3, 9) && version < Version::new(0, 4, 0));
    }
}
