//! Las canciones que ya se separaron, cada una en su carpeta:
//!
//! ```text
//! canciones/<huella>/original.mp3   una copia de tu archivo, tal como venía
//!                    guitarra.flac  vientos.flac  ...   los instrumentos que suenan
//!                    resumen.json   lo que se sabe de la canción
//!                    sesion.json  sesion_vientos.json  ...   de cada instrumento, el tramo elegido, su análisis y
//!                                   tus cambios
//!                    riffs.json     los riffs de la guitarra, cada uno con su análisis y tus cambios
//!                    improvisacion.json   los acordes corregidos y la frase que estás practicando
//!                    abierta_vientos/   lo que se escucha con ese instrumento elegido: se arma al abrirla y se
//!                                   borra después, porque sin comprimir pesa diez veces más
//!                        cancion.wav  sola.wav  baja.wav  sin.wav
//!                        frase-<huella>.wav       esa frase sobre la canción sin el instrumento
//!                        metronomo-<huella>.wav   lo último que se escuchó con metrónomo
//! ```

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use anyhow::Context;
use nucleo::{Analisis, Cambio, Instrumento, Nota, Resumen, Tramo, corregir, sonar};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::audio;
use crate::improvisacion::Improvisacion;

pub struct Biblioteca {
    raiz: PathBuf,
}

/// Una canción guardada. `id` es la huella del archivo original.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Guardada {
    pub id: String,
    pub titulo: String,
    pub afinacion: String,
    pub instrumento: Instrumento,
    /// El último tramo que se sacó, si ya se eligió uno.
    pub tramo: Option<Tramo>,
    pub improvisada: bool,
    /// Cuántos riffs se le sacaron.
    pub riffs: usize,
    /// Los bytes que ocupa mientras está cerrada.
    pub peso: u64,
}

/// Lo que se retoma al volver a abrir una canción.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sesion {
    pub analisis: Analisis,
    pub cambios: Vec<Cambio>,
}

impl Sesion {
    /// Las notas están como se oyeron; a lo más se eligió otra afinación.
    pub fn sin_corregir(&self) -> bool {
        self.cambios.iter().all(|c| matches!(c, Cambio::Afinar { .. }))
    }
}

/// Un riff y la sesión en que se practica.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RiffGuardado {
    /// Dónde se toca, en orden.
    pub veces: Vec<Tramo>,
    #[serde(flatten)]
    pub sesion: Sesion,
}

#[derive(Serialize, Deserialize)]
struct Ficha {
    titulo: String,
    resumen: Resumen,
}

#[derive(Clone, PartialEq)]
pub struct Carpeta(PathBuf);

/// Los audios de una canción abierta, con uno de sus instrumentos aparte.
#[derive(PartialEq)]
pub struct Audios(PathBuf);

/// La app se llamó Sacasolos: trae las canciones y el modelo que quedaron en la carpeta de ese nombre.
pub fn mudar(antes: &Path, ahora: &Path) -> std::io::Result<()> {
    for nombre in ["canciones", "modelos"] {
        let (de, a) = (antes.join(nombre), ahora.join(nombre));
        if de.exists() && !a.exists() {
            fs::create_dir_all(ahora)?;
            fs::rename(de, a)?;
        }
    }
    Ok(())
}

/// El audio de algo que se mezcla sobre la marcha en `carpeta`: `crear` lo escribe si todavía no está. Cada mezcla
/// tiene su nombre, para que el reproductor no se quede con la anterior, y de cada `tipo` solo se conserva la última.
pub fn mezcla(
    carpeta: &Path,
    tipo: &str,
    que_suena: &impl Serialize,
    crear: impl FnOnce(&Path) -> std::io::Result<()>,
) -> anyhow::Result<PathBuf> {
    let ruta = carpeta.join(format!("{tipo}-{}.wav", huella(&serde_json::to_vec(que_suena)?)));
    if ruta.exists() {
        return Ok(ruta);
    }
    for vieja in fs::read_dir(carpeta)?.flatten() {
        if vieja.file_name().to_string_lossy().starts_with(&format!("{tipo}-")) {
            // en Windows no se puede borrar mientras el reproductor la suelta; se irá con la próxima
            let _ = fs::remove_file(vieja.path());
        }
    }
    // primero a un lado: una a medias no puede pasar por completa
    let a_medias = carpeta.join(format!("{tipo}.nuevo"));
    crear(&a_medias)?;
    fs::rename(a_medias, &ruta)?;
    Ok(ruta)
}

fn huella(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().take(8).map(|b| format!("{b:02x}")).collect()
}

impl Biblioteca {
    pub fn en(raiz: PathBuf) -> Self {
        Self { raiz }
    }

    /// La misma canción da la misma carpeta aunque el archivo cambie de nombre o de lugar.
    pub fn carpeta_de(&self, archivo: &Path) -> anyhow::Result<Carpeta> {
        let bytes = fs::read(archivo).with_context(|| format!("No se pudo abrir {}", archivo.display()))?;
        Ok(self.carpeta(&huella(&bytes)))
    }

    pub fn carpeta(&self, id: &str) -> Carpeta {
        Carpeta(self.raiz.join(id))
    }

    fn carpetas(&self) -> impl Iterator<Item = Carpeta> {
        fs::read_dir(&self.raiz).into_iter().flatten().flatten().map(|entrada| Carpeta(entrada.path()))
    }

    /// Borra los audios que se arman al abrir, menos los que se estén usando.
    pub fn cerrar(&self, en_uso: Option<&Audios>) {
        let armados = self.carpetas().flat_map(|c| fs::read_dir(c.0).into_iter().flatten().flatten());
        for ruta in armados.map(|entrada| entrada.path()).filter(|ruta| ruta.is_dir()) {
            if en_uso.is_none_or(|audios| audios.0 != ruta) {
                // en Windows no se puede mientras el reproductor los suelta; se irán con la próxima
                let _ = desarmar(&ruta);
            }
        }
    }

    /// De la más reciente a la más antigua.
    pub fn guardadas(&self) -> Vec<Guardada> {
        let mut halladas: Vec<(SystemTime, Guardada)> = self
            .carpetas()
            .filter_map(|carpeta| {
                let (titulo, resumen) = carpeta.resumen()?;
                let instrumento = carpeta.ultimo_instrumento(&resumen);
                let usada = ["resumen.json", "improvisacion.json", "riffs.json", &archivo_de_sesion(instrumento)]
                    .iter()
                    .filter_map(|nombre| carpeta.modificado(nombre))
                    .max()?;
                let (afinacion, tramo) = match carpeta.sesion(instrumento) {
                    Some(s) => (corregir(&s.analisis, &s.cambios).afinacion, Some(s.analisis.tramo)),
                    None => (resumen.afinacion, None),
                };
                let improvisada = carpeta.improvisacion().is_some();
                let riffs = carpeta.riffs().map_or(0, |riffs| riffs.len());
                let id = carpeta.0.file_name()?.to_str()?.into();
                let peso = carpeta.peso();
                let afinacion = afinacion.nombre;
                Some((usada, Guardada { id, titulo, afinacion, instrumento, tramo, improvisada, riffs, peso }))
            })
            .collect();
        halladas.sort_by_key(|(usada, _)| std::cmp::Reverse(*usada));
        halladas.into_iter().map(|(_, g)| g).collect()
    }
}

/// Primero le cambia el nombre: a medio borrar no puede pasar por completa.
fn desarmar(ruta: &Path) -> std::io::Result<()> {
    let a_medias = ruta.with_file_name("a_medias");
    if ruta != a_medias {
        let _ = fs::remove_dir_all(&a_medias);
        fs::rename(ruta, &a_medias)?;
    }
    fs::remove_dir_all(a_medias)
}

fn archivo_de_sesion(instrumento: Instrumento) -> String {
    match instrumento {
        Instrumento::Guitarra => "sesion.json".into(),
        otro => format!("sesion_{}.json", otro.clave()),
    }
}

impl Carpeta {
    /// Guarda la canción que viene en `archivo` y sus instrumentos. Falta el resumen para que aparezca en la lista.
    pub fn crear(&self, archivo: &Path, pistas: &[(Instrumento, &[f32])]) -> anyhow::Result<()> {
        self.borrar()?; // puede haber quedado algo a medias
        fs::create_dir_all(&self.0)?;
        let original = Path::new("original").with_extension(archivo.extension().unwrap_or_default());
        fs::copy(archivo, self.0.join(original))?;
        for (instrumento, pista) in pistas {
            audio::escribir_flac(&self.pista(*instrumento), pista)?;
        }
        Ok(())
    }

    fn pista(&self, instrumento: Instrumento) -> PathBuf {
        self.0.join(instrumento.clave()).with_extension("flac")
    }

    /// Arma lo que se escucha con ese instrumento aparte, y devuelve también su pista.
    pub fn abrir(&self, instrumento: Instrumento) -> anyhow::Result<(Audios, Vec<f32>)> {
        self.comprimir()?;
        let original = fs::read_dir(&self.0)?
            .flatten()
            .map(|entrada| entrada.path())
            .find(|ruta| ruta.file_stem().is_some_and(|nombre| nombre == "original"))
            .context("Falta la canción")?;
        let (cancion, pista) = std::thread::scope(|hilos| {
            let cancion = hilos.spawn(|| audio::leer(&original));
            let pista = audio::leer(&self.pista(instrumento));
            (cancion.join().expect("leer no se cae"), pista)
        });
        let (cancion, pista) = (cancion?, pista?);
        let audios = Audios(self.0.join(format!("abierta_{}", instrumento.clave())));
        if !audios.0.exists() {
            /// 12 dB menos: se alcanza a seguir y no tapa a quien toca encima.
            const BAJA: f32 = 0.25;
            let con_la_pista_a = |volumen: f32| -> Vec<f32> {
                cancion.iter().zip(&pista).map(|(c, p)| c - (1.0 - volumen) * p).collect()
            };
            // primero a un lado: si está con su nombre, está completa
            let a_medias = Audios(self.0.join("a_medias"));
            fs::create_dir_all(&a_medias.0)?;
            audio::escribir_wav(&a_medias.cancion(), &cancion)?;
            audio::escribir_wav(&a_medias.sola(), &pista)?;
            audio::escribir_wav(&a_medias.baja(), &con_la_pista_a(BAJA))?;
            audio::escribir_wav(&a_medias.sin(), &con_la_pista_a(0.0))?;
            fs::rename(a_medias.0, &audios.0)?;
        }
        Ok((audios, pista))
    }

    /// Las primeras versiones guardaban sin comprimir todo lo que se escucha.
    fn comprimir(&self) -> anyhow::Result<()> {
        for (antes, ahora) in [("cancion.wav", "original.flac"), ("guitarra.wav", "guitarra.flac")] {
            let antes = self.0.join(antes);
            if antes.exists() {
                audio::escribir_flac(&self.0.join(ahora), &audio::leer(&antes)?)?;
                fs::remove_file(antes)?;
            }
        }
        for ruta in fs::read_dir(&self.0)?.flatten().map(|entrada| entrada.path()) {
            if ruta.extension().is_some_and(|e| e == "wav") && ruta.file_stem().is_some_and(|n| n != "original") {
                fs::remove_file(ruta)?;
            }
        }
        Ok(())
    }

    /// La canción con todo lo que se le corrigió. No hay vuelta atrás.
    pub fn borrar(&self) -> std::io::Result<()> {
        match fs::remove_dir_all(&self.0) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }

    fn peso(&self) -> u64 {
        let archivos = fs::read_dir(&self.0).into_iter().flatten().flatten();
        archivos.filter_map(|entrada| entrada.metadata().ok()).filter(|m| m.is_file()).map(|m| m.len()).sum()
    }

    /// Se escribe al final de todo: si existe, los audios están completos.
    pub fn guardar_resumen(&self, titulo: &str, resumen: &Resumen) -> anyhow::Result<()> {
        self.escribir("resumen.json", &Ficha { titulo: titulo.into(), resumen: resumen.clone() })
    }

    pub fn resumen(&self) -> Option<(String, Resumen)> {
        self.leer::<Ficha>("resumen.json").map(|f| (f.titulo, f.resumen))
    }

    pub fn guardar_sesion(&self, sesion: &Sesion) -> anyhow::Result<()> {
        self.escribir(&archivo_de_sesion(sesion.analisis.instrumento), sesion)
    }

    pub fn sesion(&self, instrumento: Instrumento) -> Option<Sesion> {
        self.leer(&archivo_de_sesion(instrumento))
    }

    /// Con el que se trabajó por última vez o, si todavía no se saca nada, el que lleva el solo.
    pub fn ultimo_instrumento(&self, resumen: &Resumen) -> Instrumento {
        let instrumentos = || resumen.partes.iter().map(|p| p.instrumento);
        instrumentos()
            .filter_map(|i| {
                let riffs = self.modificado("riffs.json").filter(|_| i == Instrumento::Guitarra);
                Some((self.modificado(&archivo_de_sesion(i)).max(riffs)?, i))
            })
            .max_by_key(|(cuando, _)| *cuando)
            .map(|(_, i)| i)
            .or(instrumentos().next())
            .unwrap_or_default()
    }

    fn modificado(&self, nombre: &str) -> Option<SystemTime> {
        fs::metadata(self.0.join(nombre)).and_then(|m| m.modified()).ok()
    }

    pub fn guardar_riffs(&self, riffs: &[RiffGuardado]) -> anyhow::Result<()> {
        self.escribir("riffs.json", &riffs)
    }

    pub fn riffs(&self) -> Option<Vec<RiffGuardado>> {
        self.leer("riffs.json")
    }

    pub fn guardar_improvisacion(&self, improvisacion: &Improvisacion) -> anyhow::Result<()> {
        self.escribir("improvisacion.json", improvisacion)
    }

    pub fn improvisacion(&self) -> Option<Improvisacion> {
        self.leer("improvisacion.json")
    }

    fn escribir(&self, nombre: &str, valor: &impl Serialize) -> anyhow::Result<()> {
        // primero a un lado: si la app se cierra a la mitad, lo anterior sigue intacto
        let a_medias = self.0.join(format!("{nombre}.nuevo"));
        fs::write(&a_medias, serde_json::to_vec(valor)?)?;
        Ok(fs::rename(a_medias, self.0.join(nombre))?)
    }

    /// Un archivo dañado o de una versión anterior cuenta como si no estuviera.
    fn leer<T: DeserializeOwned>(&self, nombre: &str) -> Option<T> {
        serde_json::from_slice(&fs::read(self.0.join(nombre)).ok()?).ok()
    }
}

impl Audios {
    pub fn cancion(&self) -> PathBuf {
        self.0.join("cancion.wav")
    }

    pub fn sola(&self) -> PathBuf {
        self.0.join("sola.wav")
    }

    pub fn baja(&self) -> PathBuf {
        self.0.join("baja.wav")
    }

    /// La canción sin el instrumento.
    pub fn sin(&self) -> PathBuf {
        self.0.join("sin.wav")
    }

    /// La canción sin el instrumento y, en `tramo`, una guitarra tocando `notas`, que parten en 0 con él.
    pub fn con_guitarra(&self, tipo: &str, notas: &[Nota], cents: f64, tramo: Tramo) -> anyhow::Result<PathBuf> {
        self.mezcla(tipo, &(tramo, notas), |ruta| {
            let guitarra = sonar(notas, cents, tramo.hasta - tramo.desde);
            audio::sumar_guitarra(&self.sin(), ruta, &guitarra, tramo.desde)
        })
        .context("No se pudo preparar el audio con la guitarra")
    }

    /// Lo que hace [`mezcla`], entre los audios de esta canción.
    pub fn mezcla(
        &self,
        tipo: &str,
        que_suena: &impl Serialize,
        crear: impl FnOnce(&Path) -> std::io::Result<()>,
    ) -> anyhow::Result<PathBuf> {
        mezcla(&self.0, tipo, que_suena, crear)
    }

    pub fn tiene(&self, archivo: &Path) -> bool {
        archivo.parent() == Some(&*self.0)
    }
}

#[cfg(test)]
pub mod pruebas {
    use nucleo::{Acorde, Afinacion, Armonia, Clase, Confianza, Escala, Modo, Nota, Parte, Pulso, SR};

    use super::*;

    fn afinacion() -> Afinacion {
        Afinacion {
            clave: "estandar".into(),
            nombre: "Estándar".into(),
            cuerdas: vec![40, 45, 50, 55, 59, 64],
            confianza: Confianza::Alta,
            motivo: String::new(),
        }
    }

    /// Dieciséis segundos en La menor, a 120.
    pub fn resumen() -> Resumen {
        let beats: Vec<f64> = (0..=32).map(|i| i as f64 * 0.5).collect();
        let pulso = Pulso { unos: (0..32).step_by(4).collect(), beats, bpm: 120.0 };
        let acorde = |desde, raiz, clase| Acorde { desde, hasta: desde + 8.0, raiz, clase };
        Resumen {
            afinacion: afinacion(),
            cents: -14.0,
            pulso,
            partes: vec![
                Parte { instrumento: Instrumento::Vientos, contorno: vec![None, Some(64.5)], ..Parte::default() },
                Parte::default(),
            ],
            armonia: Armonia {
                acordes: vec![acorde(0.0, 9, Clase::Menor), acorde(8.0, 5, Clase::Mayor)],
                escala: Escala { tonica: 9, modo: Modo::Menor },
            },
            motivos: Vec::new(),
        }
    }

    #[test]
    fn la_misma_cancion_da_la_misma_carpeta() {
        let dir = tempfile::tempdir().unwrap();
        let biblioteca = Biblioteca::en(dir.path().join("canciones"));
        let (uno, otro) = (dir.path().join("a.mp3"), dir.path().join("b.mp3"));
        fs::write(&uno, b"lo mismo").unwrap();
        fs::write(&otro, b"lo mismo").unwrap();
        assert_eq!(biblioteca.carpeta_de(&uno).unwrap().0, biblioteca.carpeta_de(&otro).unwrap().0);
    }

    fn analisis(instrumento: Instrumento) -> Analisis {
        Analisis {
            oido: nucleo::OIDO,
            tramo: Tramo { desde: 1.0, hasta: 9.0 },
            instrumento,
            notas: vec![Nota::nueva(0.0, 0.5, 64)],
            octavas: 0,
            cuerdas: Vec::new(),
            afinacion: afinacion(),
            pulso: resumen().pulso,
            cents: -14.0,
        }
    }

    fn seno(paso: f32) -> Vec<f32> {
        (0..4 * SR).map(|i| (i as f32 * paso).sin() * 0.3).collect()
    }

    /// Dos segundos de guitarra y saxo sobre un fondo parejo.
    fn con_una_cancion() -> (tempfile::TempDir, Biblioteca, Carpeta) {
        let dir = tempfile::tempdir().unwrap();
        let archivo = dir.path().join("Mi canción.WAV");
        let (guitarra, saxo) = (seno(0.03), seno(0.07));
        let mezcla: Vec<f32> = guitarra.iter().zip(&saxo).map(|(g, s)| g + s + 0.2).collect();
        audio::escribir_wav(&archivo, &mezcla).unwrap();
        let biblioteca = Biblioteca::en(dir.path().join("canciones"));
        let carpeta = biblioteca.carpeta("abc");
        carpeta.crear(&archivo, &[(Instrumento::Vientos, &saxo), (Instrumento::Guitarra, &guitarra)]).unwrap();
        carpeta.guardar_resumen("Mi canción", &resumen()).unwrap();
        (dir, biblioteca, carpeta)
    }

    fn cuantos(carpeta: &Carpeta) -> usize {
        fs::read_dir(&carpeta.0).unwrap().count()
    }

    #[test]
    fn al_abrirla_arma_lo_que_se_escucha() {
        let (_dir, _, carpeta) = con_una_cancion();
        for (instrumento, propia, otra) in [(Instrumento::Guitarra, 0.03, 0.07), (Instrumento::Vientos, 0.07, 0.03)] {
            let (audios, pista) = carpeta.abrir(instrumento).unwrap();
            let (propia, otra) = (seno(propia), seno(otra));
            let suena = |ruta: PathBuf, fondo: f32, volumen: f32| {
                let audio = audio::leer(&ruta).unwrap();
                assert_eq!(audio.len(), pista.len());
                let calza = |i: usize| (audio[i] - fondo * (otra[i] + 0.2) - volumen * propia[i]).abs() < 1e-3;
                (0..audio.len()).all(calza)
            };
            assert!(suena(audios.cancion(), 1.0, 1.0));
            assert!(suena(audios.sola(), 0.0, 1.0));
            assert!(suena(audios.baja(), 1.0, 0.25));
            assert!(suena(audios.sin(), 1.0, 0.0));
        }
    }

    #[test]
    fn cerrada_ocupa_poco_y_se_puede_volver_a_abrir() {
        let (_dir, biblioteca, carpeta) = con_una_cancion();
        let (peso, archivos) = (carpeta.peso(), cuantos(&carpeta));
        let (guitarra, _) = carpeta.abrir(Instrumento::Guitarra).unwrap();
        let (vientos, pista) = carpeta.abrir(Instrumento::Vientos).unwrap();
        assert_eq!(carpeta.peso(), peso, "lo que se borra al cerrar no cuenta");
        biblioteca.cerrar(Some(&vientos));
        assert!(vientos.cancion().exists(), "lo que se está usando no se toca");
        assert!(!guitarra.cancion().exists(), "lo del otro instrumento sí");
        biblioteca.cerrar(None);
        assert_eq!(cuantos(&carpeta), archivos);
        let (vientos, de_nuevo) = carpeta.abrir(Instrumento::Vientos).unwrap();
        assert!(de_nuevo == pista && vientos.sin().exists());
    }

    #[test]
    fn una_de_las_primeras_versiones_se_comprime_al_abrirla() {
        let (_dir, biblioteca, carpeta) = con_una_cancion();
        let (audios, guitarra) = carpeta.abrir(Instrumento::Guitarra).unwrap();
        // como quedaba antes: los audios sueltos en la carpeta, y solo la guitarra
        for suelto in ["original.WAV", "guitarra.flac", "vientos.flac"] {
            fs::remove_file(carpeta.0.join(suelto)).unwrap();
        }
        let sueltos = [("cancion", audios.cancion()), ("guitarra", audios.sola()), ("sin_guitarra", audios.sin())];
        for (nombre, ruta) in sueltos {
            fs::rename(ruta, carpeta.0.join(format!("{nombre}.wav"))).unwrap();
        }
        fs::write(carpeta.0.join("frase-1.wav"), b"audio").unwrap();
        biblioteca.cerrar(None);
        let antes = carpeta.peso();
        let (audios, de_nuevo) = carpeta.abrir(Instrumento::Guitarra).unwrap();
        assert!(de_nuevo.iter().zip(&guitarra).all(|(a, b)| (a - b).abs() < 1e-3));
        assert!(audios.cancion().exists() && carpeta.peso() < antes / 2);
        biblioteca.cerrar(None);
        assert_eq!(cuantos(&carpeta), 3, "la canción, la guitarra y el resumen");
    }

    #[test]
    fn borrada_no_deja_nada() {
        let (_dir, biblioteca, carpeta) = con_una_cancion();
        carpeta.abrir(Instrumento::Guitarra).unwrap();
        carpeta.borrar().unwrap();
        assert!(!carpeta.0.exists() && biblioteca.guardadas().is_empty());
        carpeta.borrar().unwrap(); // si ya no estaba, da lo mismo
    }

    #[test]
    fn cada_instrumento_retoma_su_sesion() {
        let (_dir, _, carpeta) = con_una_cancion();
        assert_eq!(carpeta.ultimo_instrumento(&resumen()), Instrumento::Vientos, "el que lleva el solo");
        let sesion = |instrumento, cuerda| Sesion {
            analisis: analisis(instrumento),
            cambios: vec![Cambio::Mover { nota: 0, cuerda }, Cambio::Afinar { clave: "eb".into() }],
        };
        let (saxo, guitarra) = (sesion(Instrumento::Vientos, 4), sesion(Instrumento::Guitarra, 3));
        carpeta.guardar_sesion(&saxo).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        carpeta.guardar_sesion(&guitarra).unwrap();
        assert_eq!(carpeta.sesion(Instrumento::Vientos), Some(saxo));
        assert_eq!(carpeta.sesion(Instrumento::Guitarra), Some(guitarra));
        assert_eq!(carpeta.ultimo_instrumento(&resumen()), Instrumento::Guitarra, "con el que se trabajó al final");
    }

    /// Hasta la 0.3.8 no se anotaba con qué versión se había sacado la tab.
    #[test]
    fn lo_sacado_por_una_version_anterior_se_reconoce() {
        let guardada = |instrumento, cambios| {
            let mut json = serde_json::to_value(Sesion { analisis: analisis(instrumento), cambios }).unwrap();
            json["analisis"].as_object_mut().unwrap().remove("oido");
            serde_json::from_value::<Sesion>(json).unwrap()
        };
        let afinada = guardada(Instrumento::Guitarra, vec![Cambio::Afinar { clave: "eb".into() }]);
        assert!(afinada.analisis.saldria_mejor() && afinada.sin_corregir());
        let corregida = guardada(Instrumento::Guitarra, vec![Cambio::Borrar { nota: 0 }]);
        assert!(corregida.analisis.saldria_mejor() && !corregida.sin_corregir());
        // los demás instrumentos se oyen igual que antes
        assert!(!guardada(Instrumento::Vientos, Vec::new()).analisis.saldria_mejor());
        assert!(!analisis(Instrumento::Guitarra).saldria_mejor());
    }

    #[test]
    fn la_lista_dice_en_que_quedo_cada_cancion() {
        let (_dir, biblioteca, carpeta) = con_una_cancion();
        let recien = Guardada {
            id: "abc".into(),
            titulo: "Mi canción".into(),
            afinacion: "Estándar".into(),
            instrumento: Instrumento::Vientos,
            tramo: None,
            improvisada: false,
            riffs: 0,
            peso: carpeta.peso(),
        };
        assert_eq!(biblioteca.guardadas(), [recien]);

        let analisis = analisis(Instrumento::Guitarra);
        carpeta.guardar_sesion(&Sesion { analisis, cambios: vec![Cambio::Afinar { clave: "eb".into() }] }).unwrap();
        let [con_solo] = biblioteca.guardadas().try_into().unwrap();
        assert_eq!((con_solo.instrumento, con_solo.tramo.unwrap().hasta), (Instrumento::Guitarra, 9.0));
        assert!(con_solo.afinacion.starts_with("Medio tono abajo"), "{}", con_solo.afinacion);
    }

    #[test]
    fn los_riffs_quedan_con_sus_correcciones() {
        let (_dir, biblioteca, carpeta) = con_una_cancion();
        assert_eq!(carpeta.riffs(), None);
        let sesion = Sesion { analisis: analisis(Instrumento::Guitarra), cambios: vec![Cambio::Borrar { nota: 0 }] };
        let veces = vec![Tramo { desde: 1.0, hasta: 5.0 }, Tramo { desde: 9.0, hasta: 13.0 }];
        let riffs = vec![RiffGuardado { veces, sesion }];
        carpeta.guardar_riffs(&riffs).unwrap();
        assert_eq!(carpeta.riffs(), Some(riffs));
        assert_eq!(biblioteca.guardadas()[0].riffs, 1);
    }

    #[test]
    fn de_cada_mezcla_se_guarda_solo_la_ultima() {
        let (_dir, _, carpeta) = con_una_cancion();
        let (audios, _) = carpeta.abrir(Instrumento::Vientos).unwrap();
        let crear = |ruta: &Path| fs::write(ruta, b"audio");
        let una = audios.mezcla("frase", &[1, 2, 3], crear).unwrap();
        assert_eq!(audios.mezcla("frase", &[1, 2, 3], |_| panic!("ya estaba")).unwrap(), una);
        let clics = audios.mezcla("metronomo", &[1], crear).unwrap();
        let otra = audios.mezcla("frase", &[4], crear).unwrap();
        assert!(otra.exists() && clics.exists() && !una.exists());
    }

    #[test]
    fn lo_guardado_con_el_nombre_anterior_se_muda_una_vez() {
        let dir = tempfile::tempdir().unwrap();
        let (antes, ahora) = (dir.path().join("sacasolos"), dir.path().join("punteo"));
        mudar(&antes, &ahora).unwrap(); // quien parte de cero no tiene nada que mudar
        assert!(!ahora.exists());
        fs::create_dir_all(antes.join("canciones/abc")).unwrap();
        mudar(&antes, &ahora).unwrap();
        assert!(ahora.join("canciones/abc").exists() && !antes.join("canciones").exists());
        // si volviera a aparecer algo ahí, no pisa lo nuevo
        fs::create_dir_all(antes.join("canciones/otra")).unwrap();
        mudar(&antes, &ahora).unwrap();
        assert!(ahora.join("canciones/abc").exists() && !ahora.join("canciones/otra").exists());
    }

    #[test]
    fn una_carpeta_a_medias_no_aparece() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("cortada")).unwrap();
        fs::write(dir.path().join("cortada/resumen.json"), b"{\"titulo\":").unwrap();
        assert_eq!(Biblioteca::en(dir.path().into()).guardadas(), []);
    }
}
