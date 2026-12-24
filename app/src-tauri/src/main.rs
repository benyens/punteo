#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod actualizar;
mod audio;
mod biblioteca;
mod descarga;
mod en_vivo;
mod improvisacion;
mod modelo;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use anyhow::Context;
use nucleo::{
    Acorde, Afinacion, Analisis, Cambio, Cancion, Escala, Formato, Instrumento, NotaTab, Papel, Pistas, Posicion,
    Pulso, Resumen, Tab, Tramo, corregir, escuchar, exportar, nombres, papeles, posiciones,
};
use separador::Avance;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, RunEvent, State};

use biblioteca::{Audios, Biblioteca, Carpeta, Guardada, Sesion};
use en_vivo::{EnVivo, Entrada, Practica};
use improvisacion::{Accion, Idea, Improvisacion};

/// Lo que está abierto en la ventana.
struct Abierta {
    titulo: String,
    carpeta: Carpeta,
    audios: Audios,
    cancion: Cancion,
    sesion: Option<Sesion>,
    improvisacion: Option<Improvisacion>,
}

impl Abierta {
    fn tab(&self) -> Option<Tab> {
        self.sesion.as_ref().map(|s| corregir(&s.analisis, &s.cambios))
    }
}

#[derive(Default)]
struct Estado {
    abierta: Mutex<Option<Abierta>>,
    separando: Mutex<Option<Arc<Avance>>>,
    en_vivo: Mutex<Option<EnVivo>>,
}

impl Estado {
    fn abierta(&self) -> MutexGuard<'_, Option<Abierta>> {
        self.abierta.lock().unwrap_or_else(|envenenado| envenenado.into_inner())
    }

    fn separando(&self) -> MutexGuard<'_, Option<Arc<Avance>>> {
        self.separando.lock().unwrap_or_else(|envenenado| envenenado.into_inner())
    }

    fn en_vivo(&self) -> MutexGuard<'_, Option<EnVivo>> {
        self.en_vivo.lock().unwrap_or_else(|envenenado| envenenado.into_inner())
    }
}

/// Los errores llegan a la ventana como el texto que se muestra.
type Respuesta<T> = Result<T, String>;

fn en_palabras(error: anyhow::Error) -> String {
    error.to_string()
}

#[derive(Serialize)]
struct VistaCancion {
    titulo: String,
    dur: f64,
    resumen: Resumen,
    /// El que está elegido; los demás están en el resumen.
    instrumento: Instrumento,
    cancion: PathBuf,
    sola: PathBuf,
    baja: PathBuf,
    sin: PathBuf,
    tab: Option<VistaTab>,
    improvisada: bool,
}

#[derive(Serialize)]
struct VistaTab {
    tramo: Tramo,
    notas: Vec<NotaTab>,
    afinacion: Afinacion,
    pulso: Pulso,
    cents: f64,
    octavas: i32,
    cambios: usize,
}

#[derive(Serialize)]
struct VistaAcorde {
    #[serde(flatten)]
    acorde: Acorde,
    nombre: String,
    /// De Do a Si, igual que los papeles.
    notas: [&'static str; 12],
    papeles: [Option<Papel>; 12],
}

#[derive(Serialize)]
struct VistaImprovisacion {
    /// La frase puesta en su lugar de la canción entera; sin frase, una tab vacía.
    #[serde(flatten)]
    tab: VistaTab,
    acordes: Vec<VistaAcorde>,
    escala: Escala,
    posiciones: Vec<Posicion>,
    frase: Option<VistaFrase>,
}

#[derive(Serialize)]
struct VistaFrase {
    tramo: Tramo,
    posicion: Posicion,
    audio: PathBuf,
}

impl VistaCancion {
    fn de(a: &Abierta) -> Self {
        Self {
            titulo: a.titulo.clone(),
            dur: a.cancion.dur(),
            resumen: a.cancion.resumen().clone(),
            instrumento: a.cancion.instrumento(),
            cancion: a.audios.cancion(),
            sola: a.audios.sola(),
            baja: a.audios.baja(),
            sin: a.audios.sin(),
            tab: a.sesion.as_ref().map(VistaTab::de),
            improvisada: a.improvisacion.is_some(),
        }
    }
}

impl VistaTab {
    fn de(sesion: &Sesion) -> Self {
        let tab = corregir(&sesion.analisis, &sesion.cambios);
        let Analisis { tramo, cents, octavas, .. } = sesion.analisis;
        Self {
            tramo,
            notas: tab.notas,
            afinacion: tab.afinacion,
            pulso: tab.pulso,
            cents,
            octavas,
            cambios: sesion.cambios.len(),
        }
    }
}

#[derive(Clone, Serialize)]
struct Paso {
    etapa: &'static str,
    porcentaje: Option<u32>,
}

fn biblioteca(app: &AppHandle) -> anyhow::Result<Biblioteca> {
    Ok(Biblioteca::en(app.path().app_data_dir()?.join("canciones")))
}

#[tauri::command]
fn guardadas(app: AppHandle) -> Respuesta<Vec<Guardada>> {
    biblioteca(&app).map(|b| b.guardadas()).map_err(en_palabras)
}

#[tauri::command]
fn afinaciones() -> Vec<(&'static str, &'static str)> {
    nucleo::afinaciones()
}

/// Abre un archivo de audio. Si ya se había separado, es inmediato. Devuelve `null` si se canceló.
#[tauri::command(async)]
fn abrir(app: AppHandle, estado: State<Estado>, ruta: PathBuf) -> Respuesta<Option<VistaCancion>> {
    let carpeta = biblioteca(&app).and_then(|b| b.carpeta_de(&ruta)).map_err(en_palabras)?;
    let abierta = match retomar(&carpeta, None) {
        Some(a) => Some(a),
        None => separar_y_escuchar(&app, &estado, &ruta, &carpeta).map_err(en_palabras)?,
    };
    abierta.map(|a| mostrar(&app, &estado, a)).transpose()
}

#[tauri::command(async)]
fn abrir_guardada(app: AppHandle, estado: State<Estado>, id: String) -> Respuesta<VistaCancion> {
    let carpeta = biblioteca(&app).map_err(en_palabras)?.carpeta(&id);
    let abierta = retomar(&carpeta, None).ok_or(YA_NO_ESTAN)?;
    mostrar(&app, &estado, abierta)
}

const YA_NO_ESTAN: &str = "Los archivos de esta canción ya no están. Ábrela de nuevo desde el mp3.";

/// Pasa a sacar los solos de otro instrumento de la canción abierta.
#[tauri::command(async)]
fn cambiar_instrumento(app: AppHandle, estado: State<Estado>, instrumento: Instrumento) -> Respuesta<VistaCancion> {
    let carpeta = con_la_abierta(&estado, |a| Ok(a.carpeta.clone()))?;
    let abierta = retomar(&carpeta, Some(instrumento)).ok_or(YA_NO_ESTAN)?;
    mostrar(&app, &estado, abierta)
}

#[tauri::command(async)]
fn borrar_cancion(app: AppHandle, estado: State<Estado>, id: String) -> Respuesta<()> {
    let biblioteca = biblioteca(&app).map_err(en_palabras)?;
    // solo lo que está en la lista: `id` termina en una ruta
    if !biblioteca.guardadas().iter().any(|g| g.id == id) {
        return Ok(());
    }
    let carpeta = biblioteca.carpeta(&id);
    let mut abierta = estado.abierta();
    if abierta.as_ref().is_some_and(|a| a.carpeta == carpeta) {
        *abierta = None;
    }
    carpeta.borrar().context("No se pudo borrar la canción. Prueba de nuevo.").map_err(en_palabras)
}

fn mostrar(app: &AppHandle, estado: &Estado, abierta: Abierta) -> Respuesta<VistaCancion> {
    biblioteca(app).map_err(en_palabras)?.cerrar(Some(&abierta.audios));
    let vista = VistaCancion::de(&abierta);
    *estado.abierta() = Some(abierta);
    Ok(vista)
}

/// `None` si la canción no estaba, o no estaba completa. Sin `instrumento`, sigue con el último.
fn retomar(carpeta: &Carpeta, instrumento: Option<Instrumento>) -> Option<Abierta> {
    let (titulo, resumen) = carpeta.resumen()?;
    let instrumento = instrumento.unwrap_or_else(|| carpeta.ultimo_instrumento(&resumen));
    let (audios, pista) = carpeta.abrir(instrumento).ok()?;
    Some(Abierta {
        titulo,
        cancion: Cancion::nueva(instrumento, audio::a_mono(&pista), resumen),
        sesion: carpeta.sesion(instrumento),
        improvisacion: carpeta.improvisacion(),
        audios,
        carpeta: carpeta.clone(),
    })
}

fn separar_y_escuchar(
    app: &AppHandle,
    estado: &Estado,
    ruta: &Path,
    carpeta: &Carpeta,
) -> anyhow::Result<Option<Abierta>> {
    let avisar = |etapa, porcentaje| {
        // si la ventana ya se cerró no hay a quién avisarle
        let _ = app.emit("avance", Paso { etapa, porcentaje });
    };
    avisar("leer", None);
    let audio = audio::leer(ruta)?;
    let modelo = modelo::obtener(&app.path().app_data_dir()?.join("modelos"), |p| avisar("bajar", Some(p)))?;

    let avance = Arc::new(Avance::default());
    *estado.separando() = Some(avance.clone());
    let separadas = std::thread::scope(|hilos| {
        let trabajo = hilos.spawn(|| separador::separar(&modelo, &audio, &avance));
        while !trabajo.is_finished() {
            avisar("separar", Some(avance.porcentaje()));
            std::thread::sleep(Duration::from_millis(200));
        }
        trabajo.join()
    });
    *estado.separando() = None;
    let separadas = separadas.map_err(|_| anyhow::anyhow!("El separador se cayó."))?;
    let Some(pistas) = separadas.context("No se pudo separar la canción")? else { return Ok(None) };

    avisar("escuchar", None);
    let resumen = escuchar(&Pistas {
        guitarra: audio::a_mono(&pistas.guitarra),
        bajo: audio::a_mono(&pistas.bajo),
        bateria: audio::a_mono(&pistas.bateria),
        voz: audio::a_mono(&pistas.voz),
        piano: audio::a_mono(&pistas.piano),
        otras: audio::a_mono(&pistas.otras),
    })?;
    let titulo = ruta.file_stem().map_or_else(|| "Sin título".into(), |n| n.to_string_lossy().replace('_', " "));
    let suenan = resumen.partes.iter().map(|parte| match parte.instrumento {
        Instrumento::Guitarra => (Instrumento::Guitarra, &*pistas.guitarra),
        Instrumento::Vientos => (Instrumento::Vientos, &*pistas.otras),
        Instrumento::Piano => (Instrumento::Piano, &*pistas.piano),
        Instrumento::Voz => (Instrumento::Voz, &*pistas.voz),
    });
    carpeta.crear(ruta, &suenan.collect::<Vec<_>>()).context("No se pudo guardar la canción")?;
    carpeta.guardar_resumen(&titulo, &resumen)?;
    retomar(carpeta, None).context(YA_NO_ESTAN).map(Some)
}

#[tauri::command]
fn cancelar(estado: State<Estado>) {
    if let Some(avance) = estado.separando().as_ref() {
        avance.cancelar();
    }
}

#[tauri::command(async)]
fn transcribir(estado: State<Estado>, tramo: Tramo) -> Respuesta<VistaTab> {
    con_la_abierta(&estado, |a| {
        a.sesion = Some(Sesion { analisis: a.cancion.transcribir(tramo), cambios: Vec::new() });
        guardar(a)
    })
}

#[tauri::command]
fn cambiar(estado: State<Estado>, cambio: Cambio) -> Respuesta<VistaTab> {
    con_la_abierta(&estado, |a| {
        if let Some(sesion) = &mut a.sesion {
            sesion.cambios.push(cambio);
        }
        guardar(a)
    })
}

#[tauri::command]
fn deshacer(estado: State<Estado>) -> Respuesta<VistaTab> {
    con_la_abierta(&estado, |a| {
        if let Some(sesion) = &mut a.sesion {
            sesion.cambios.pop();
        }
        guardar(a)
    })
}

/// La canción sin el instrumento y, en su lugar, lo que dice la tab.
#[tauri::command(async)]
fn tocar_tab(estado: State<Estado>) -> Respuesta<PathBuf> {
    con_la_abierta(&estado, |a| {
        let Analisis { tramo, cents, .. } = a.sesion.as_ref().context(SIN_TRAMO)?.analisis;
        let oidas: Vec<_> = a.tab().into_iter().flat_map(|tab| tab.notas).map(|n| n.oida).collect();
        a.audios.con_guitarra("tab", &oidas, cents, tramo)
    })
}

#[tauri::command(async)]
fn improvisar(estado: State<Estado>, accion: Accion) -> Respuesta<VistaImprovisacion> {
    con_la_abierta(&estado, |a| {
        let mut resumen = a.cancion.resumen().clone();
        if let Some(tab) = a.tab() {
            resumen.afinacion = tab.afinacion;
        }
        let solo_mirar = matches!(accion, Accion::Abrir);
        let improvisacion = a.improvisacion.get_or_insert_default();
        improvisacion.hacer(accion, &resumen);
        if !solo_mirar {
            a.carpeta.guardar_improvisacion(improvisacion).context("No se pudieron guardar los cambios")?;
        }
        ver_improvisacion(improvisacion, &resumen, &a.audios, a.cancion.dur())
    })
}

fn ver_improvisacion(
    improvisacion: &Improvisacion,
    resumen: &Resumen,
    audios: &Audios,
    dur: f64,
) -> anyhow::Result<VistaImprovisacion> {
    let mut notas = improvisacion.tab().map_or_else(Vec::new, |tab| tab.notas);
    let mut frase = None;
    if let Some(Idea { analisis, posicion, .. }) = improvisacion.idea() {
        let tramo = analisis.tramo;
        let oidas: Vec<_> = notas.iter().map(|n| n.oida.clone()).collect();
        let audio = audios.con_guitarra("frase", &oidas, resumen.cents, tramo)?;
        frase = Some(VistaFrase { tramo, posicion: *posicion, audio });
        for nota in &mut notas {
            nota.oida.ini += tramo.desde;
            nota.oida.fin += tramo.desde;
        }
    }
    let afinacion = improvisacion.afinacion(resumen).clone();
    let armonia = improvisacion.armonia(resumen);
    let acordes = armonia.acordes.iter().map(|&acorde| VistaAcorde {
        nombre: acorde.nombre(&armonia.escala),
        notas: nombres(&armonia.escala, &acorde),
        papeles: papeles(&armonia.escala, &acorde),
        acorde,
    });
    Ok(VistaImprovisacion {
        acordes: acordes.collect(),
        escala: armonia.escala,
        posiciones: posiciones(&armonia.escala, &afinacion.cuerdas),
        frase,
        tab: VistaTab {
            tramo: Tramo { desde: 0.0, hasta: dur },
            notas,
            afinacion,
            pulso: resumen.pulso.clone(),
            cents: resumen.cents,
            octavas: 0,
            cambios: improvisacion.ajustes(),
        },
    })
}

/// Una de las pistas de la canción abierta, con un clic en cada beat. Va mezclado en el audio para que caiga justo
/// a cualquier velocidad.
#[tauri::command(async)]
fn con_metronomo(estado: State<Estado>, pista: PathBuf) -> Respuesta<PathBuf> {
    con_la_abierta(&estado, |a| {
        anyhow::ensure!(a.audios.tiene(&pista), "Esa pista no es de la canción abierta.");
        let pulso = &a.cancion.resumen().pulso;
        a.audios
            .mezcla("metronomo", &pista, |ruta| audio::sumar_metronomo(&pista, ruta, pulso))
            .context("No se pudo agregar el metrónomo")
    })
}

#[tauri::command(async)]
fn entradas() -> Respuesta<Vec<Entrada>> {
    en_vivo::entradas().map_err(en_palabras)
}

/// Escucha la guitarra y manda a la ventana lo que va oyendo, como eventos `oido`.
#[tauri::command(async)]
fn practicar(app: AppHandle, estado: State<Estado>, entrada: Option<String>, practica: Practica) -> Respuesta<()> {
    let mut en_vivo = estado.en_vivo();
    let sigue = |abierta: &EnVivo| abierta.entrada == entrada && abierta.practicar(practica.clone());
    if !en_vivo.as_ref().is_some_and(sigue) {
        *en_vivo = None; // suelta la anterior antes de abrir otra
        let avisar = move |aviso| {
            // si la ventana ya se cerró no hay a quién avisarle
            let _ = app.emit("oido", aviso);
        };
        let abierta = EnVivo::abrir(entrada, avisar).map_err(en_palabras)?;
        abierta.practicar(practica);
        *en_vivo = Some(abierta);
    }
    Ok(())
}

#[tauri::command]
fn dejar_de_practicar(estado: State<Estado>) {
    *estado.en_vivo() = None;
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Hoja {
    Solo,
    Improvisar,
}

/// Escribe la tab en `ruta`; el formato sale de la extensión.
#[tauri::command]
fn exportar_a(estado: State<Estado>, hoja: Hoja, ruta: PathBuf) -> Respuesta<()> {
    let formato = match ruta.extension().and_then(|e| e.to_str()) {
        Some("gp5") => Formato::Gp5,
        Some("mid") => Formato::Midi,
        Some("txt") => Formato::Texto,
        _ => return Err("Elige un nombre terminado en .gp5, .mid o .txt.".into()),
    };
    con_la_abierta(&estado, |a| {
        let tab = match hoja {
            Hoja::Solo => a.tab(),
            Hoja::Improvisar => a.improvisacion.as_ref().and_then(Improvisacion::tab),
        };
        let bytes = exportar(&tab.context("Todavía no hay una tab que exportar.")?, &a.titulo, formato)?;
        std::fs::write(&ruta, bytes).with_context(|| format!("No se pudo escribir {}", ruta.display()))
    })
}

fn con_la_abierta<T>(estado: &Estado, hacer: impl FnOnce(&mut Abierta) -> anyhow::Result<T>) -> Respuesta<T> {
    let mut abierta = estado.abierta();
    hacer(abierta.as_mut().ok_or("No hay ninguna canción abierta.")?).map_err(en_palabras)
}

/// Si salió una versión más nueva que esta, cuál es.
#[tauri::command(async)]
fn version_nueva(app: AppHandle) -> Option<String> {
    actualizar::hay_nueva(&app.package_info().version).map(|version| version.to_string())
}

/// Baja e instala la última versión, y cierra esta. La nueva se abre sola.
#[tauri::command(async)]
fn actualizar_app(app: AppHandle) -> Respuesta<()> {
    let avisar = |porcentaje| {
        // si la ventana ya se cerró no hay a quién avisarle
        let _ = app.emit("actualizando", porcentaje);
    };
    para_actualizar(&app).and_then(|carpeta| actualizar::instalar(&carpeta, avisar)).map_err(en_palabras)?;
    app.exit(0);
    Ok(())
}

fn para_actualizar(app: &AppHandle) -> anyhow::Result<PathBuf> {
    Ok(app.path().app_data_dir()?.join("actualizacion"))
}

const SIN_TRAMO: &str = "Primero elige un tramo.";

fn guardar(a: &Abierta) -> anyhow::Result<VistaTab> {
    let sesion = a.sesion.as_ref().context(SIN_TRAMO)?;
    a.carpeta.guardar_sesion(sesion).context("No se pudieron guardar los cambios")?;
    Ok(VistaTab::de(sesion))
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(Estado::default())
        .setup(|app| {
            let ahora = app.path().app_data_dir()?;
            // si no se puede, se intenta de nuevo la próxima vez
            let _ = biblioteca::mudar(&ahora.with_file_name("io.github.benyens.sacasolos"), &ahora);
            // lo que se bajó para llegar a esta versión ya no sirve
            let _ = std::fs::remove_dir_all(para_actualizar(app.handle())?);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            guardadas,
            afinaciones,
            abrir,
            abrir_guardada,
            borrar_cancion,
            cambiar_instrumento,
            cancelar,
            transcribir,
            cambiar,
            deshacer,
            tocar_tab,
            improvisar,
            con_metronomo,
            entradas,
            practicar,
            dejar_de_practicar,
            exportar_a,
            version_nueva,
            actualizar_app,
        ])
        .build(tauri::generate_context!())
        .expect("no se pudo abrir la ventana")
        .run(|app, evento| {
            // al partir también, por si la última vez no alcanzó a cerrarse bien
            if let (RunEvent::Ready | RunEvent::Exit, Ok(biblioteca)) = (evento, biblioteca(app)) {
                biblioteca.cerrar(None);
            }
        });
}
