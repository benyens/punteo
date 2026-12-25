#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod actualizar;
mod audio;
mod biblioteca;
mod descarga;
mod en_vivo;
mod estudio;
mod improvisacion;
mod modelo;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use anyhow::Context;
use nucleo::{
    Acorde, Afinacion, Analisis, Cambio, Cancion, Confianza, Escala, Formato, Grado, Instrumento, Nota, NotaTab, Papel,
    Pistas, Posicion, Pulso, Resumen, Riff, Tab, Tono, Tramo, afinacion_escrita, corregir, escuchar, exportar, nombres,
    papeles, posiciones, sonar,
};
use separador::Avance;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, RunEvent, State};

use biblioteca::{Audios, Biblioteca, Carpeta, Guardada, RiffGuardado, Sesion};
use en_vivo::{EnVivo, Entrada, Practica};
use estudio::{Ejercicio, Pedido, con_metronomo as agregar_metronomo};
use improvisacion::{Accion, Idea, Improvisacion};

/// Lo que está abierto en la ventana.
struct Abierta {
    titulo: String,
    carpeta: Carpeta,
    audios: Audios,
    cancion: Cancion,
    /// La del solo.
    sesion: Option<Sesion>,
    /// `None` mientras no se busquen.
    riffs: Option<Vec<RiffGuardado>>,
    improvisacion: Option<Improvisacion>,
}

impl Abierta {
    /// La de ese riff o, sin `riff`, la del solo.
    fn sesion(&self, riff: Option<usize>) -> Option<&Sesion> {
        match riff {
            Some(cual) => self.riffs.as_ref()?.get(cual).map(|r| &r.sesion),
            None => self.sesion.as_ref(),
        }
    }

    fn tab(&self, riff: Option<usize>) -> Option<Tab> {
        self.sesion(riff).map(|s| corregir(&s.analisis, &s.cambios))
    }

    /// La afinación que elegiste a mano en el solo, si elegiste una: vale para toda la canción.
    fn afinacion_elegida(&self) -> Option<Afinacion> {
        self.tab(None).map(|tab| tab.afinacion).filter(|afinacion| afinacion.confianza == Confianza::Manual)
    }
}

#[derive(Default)]
struct Estado {
    abierta: Mutex<Option<Abierta>>,
    separando: Mutex<Option<Arc<Avance>>>,
    en_vivo: Mutex<Option<EnVivo>>,
    ejercicio: Mutex<Option<Ejercicio>>,
}

impl Estado {
    fn abierta(&self) -> MutexGuard<'_, Option<Abierta>> {
        self.abierta.lock().unwrap_or_else(|envenenado| envenenado.into_inner())
    }

    fn separando(&self) -> MutexGuard<'_, Option<Arc<Avance>>> {
        self.separando.lock().unwrap_or_else(|envenenado| envenenado.into_inner())
    }

    fn ejercicio(&self) -> MutexGuard<'_, Option<Ejercicio>> {
        self.ejercicio.lock().unwrap_or_else(|envenenado| envenenado.into_inner())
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
    /// Si ya se le buscaron y tiene.
    con_riffs: bool,
}

#[derive(Serialize)]
struct VistaRiff {
    veces: Vec<Tramo>,
    tab: VistaTab,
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
    /// Se sacó con una versión que oía peor, y tiene correcciones que se perderían al sacarla de nuevo.
    saldria_mejor: bool,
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

impl VistaAcorde {
    fn de(acorde: Acorde, escala: &Escala) -> Self {
        Self {
            nombre: acorde.nombre(escala),
            notas: nombres(escala, &acorde),
            papeles: papeles(escala, &acorde),
            acorde,
        }
    }
}

#[derive(Serialize)]
struct VistaEjercicio {
    #[serde(flatten)]
    tab: VistaTab,
    /// Los que suenan de fondo.
    acordes: Vec<VistaAcorde>,
    /// De Do a Si, qué es cada nota en lo que se estudia.
    grados: [Option<Grado>; 12],
    posiciones: Vec<Posicion>,
    posicion: usize,
    completo: PathBuf,
    fondo: PathBuf,
}

impl VistaEjercicio {
    fn de(e: &Ejercicio, pedido: &Pedido) -> Self {
        let escala = pedido.estudio.escala();
        Self {
            tab: VistaTab {
                tramo: e.leccion.analisis.tramo,
                notas: e.tab.notas.clone(),
                afinacion: e.tab.afinacion.clone(),
                pulso: e.tab.pulso.clone(),
                cents: 0.0,
                octavas: 0,
                cambios: 0,
                saldria_mejor: false,
            },
            acordes: e.leccion.acordes.iter().map(|&acorde| VistaAcorde::de(acorde, &escala)).collect(),
            grados: pedido.estudio.grados(),
            posiciones: e.posiciones.clone(),
            posicion: e.posicion,
            completo: e.completo.clone(),
            fondo: e.fondo.clone(),
        }
    }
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
            con_riffs: a.riffs.as_ref().is_some_and(|riffs| !riffs.is_empty()),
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
            saldria_mejor: sesion.analisis.saldria_mejor(),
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
    let cancion = Cancion::nueva(instrumento, audio::a_mono(&pista), resumen);
    let mut sesion = carpeta.sesion(instrumento);
    if let Some(sesion) = &mut sesion
        && sesion.analisis.saldria_mejor()
        && sesion.sin_corregir()
    {
        oir_de_nuevo(&cancion, sesion);
        // si no se puede guardar, se oye otra vez la próxima
        let _ = carpeta.guardar_sesion(sesion);
    }
    let (riffs, improvisacion) = (carpeta.riffs(), carpeta.improvisacion());
    Some(Abierta { titulo, cancion, sesion, riffs, improvisacion, audios, carpeta: carpeta.clone() })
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
        let elegida = a.afinacion_elegida();
        a.sesion = Some(Sesion { analisis: a.cancion.transcribir(tramo, elegida.as_ref()), cambios: Vec::new() });
        guardar(a, None)
    })
}

/// Los riffs de la guitarra. La primera vez los busca, y demora.
#[tauri::command(async)]
fn riffs(estado: State<Estado>) -> Respuesta<Vec<VistaRiff>> {
    con_la_abierta(&estado, |a| {
        anyhow::ensure!(a.cancion.instrumento() == Instrumento::Guitarra, "Los riffs se buscan solo en la guitarra.");
        let sirven = a.riffs.as_ref().is_some_and(|riffs| {
            riffs.iter().all(|r| !r.sesion.analisis.saldria_mejor()) || riffs.iter().any(|r| !r.sesion.sin_corregir())
        });
        if !sirven {
            let hallados = a.cancion.riffs(a.afinacion_elegida().as_ref()).into_iter();
            let nuevos: Vec<_> = hallados
                .map(|Riff { veces, analisis }| RiffGuardado {
                    veces,
                    sesion: Sesion { analisis, cambios: Vec::new() },
                })
                .collect();
            a.carpeta.guardar_riffs(&nuevos).context("No se pudieron guardar los riffs")?;
            a.riffs = Some(nuevos);
        }
        let vista = |r: &RiffGuardado| VistaRiff { veces: r.veces.clone(), tab: VistaTab::de(&r.sesion) };
        Ok(a.riffs.iter().flatten().map(vista).collect())
    })
}

#[tauri::command(async)]
fn cambiar(estado: State<Estado>, riff: Option<usize>, cambio: Cambio) -> Respuesta<VistaTab> {
    con_la_abierta(&estado, |a| {
        for sesion in a_cuales(&mut a.sesion, &mut a.riffs, riff, Some(&cambio)) {
            sesion.cambios.push(cambio.clone());
            oir_mas_abajo(&a.cancion, sesion);
        }
        guardar(a, riff)
    })
}

/// Las sesiones que toca un cambio: la que está a la vista, y si es la afinación de un riff, las de todos.
fn a_cuales<'a>(
    solo: &'a mut Option<Sesion>,
    riffs: &'a mut Option<Vec<RiffGuardado>>,
    riff: Option<usize>,
    cambio: Option<&Cambio>,
) -> Vec<&'a mut Sesion> {
    let Some(cual) = riff else { return solo.iter_mut().collect() };
    let a_todos = matches!(cambio, Some(Cambio::Afinar { .. }));
    let de_los_riffs = riffs.iter_mut().flatten().enumerate();
    de_los_riffs.filter(|(i, _)| a_todos || *i == cual).map(|(_, r)| &mut r.sesion).collect()
}

/// Con una afinación más grave que la que se dedujo, aparecen notas que antes no podían ser de la guitarra. Se oye el
/// tramo de nuevo, salvo que ya lo hayas corregido a mano.
fn oir_mas_abajo(cancion: &Cancion, sesion: &mut Sesion) {
    let nueva = corregir(&sesion.analisis, &sesion.cambios).afinacion;
    let mas_abajo = nueva.cuerdas[0] < sesion.analisis.afinacion.cuerdas[0];
    if mas_abajo && cancion.instrumento() == Instrumento::Guitarra && sesion.sin_corregir() {
        oir_de_nuevo(cancion, sesion);
    }
}

/// Saca otra vez el mismo tramo, en la afinación que está puesta.
fn oir_de_nuevo(cancion: &Cancion, sesion: &mut Sesion) {
    let Sesion { analisis, cambios } = sesion;
    let puesta = corregir(analisis, cambios).afinacion;
    // conserva la deducida, para que deshacer vuelva a ella
    let deducida = analisis.afinacion.clone();
    *analisis = Analisis { afinacion: deducida, ..cancion.transcribir(analisis.tramo, Some(&puesta)) };
}

/// La deja como está, aunque ahora se oiga mejor, y no lo vuelve a ofrecer.
#[tauri::command]
fn conservar(estado: State<Estado>) -> Respuesta<VistaTab> {
    con_la_abierta(&estado, |a| {
        if let Some(sesion) = &mut a.sesion {
            sesion.analisis.oido = nucleo::OIDO;
        }
        guardar(a, None)
    })
}

#[tauri::command]
fn deshacer(estado: State<Estado>, riff: Option<usize>) -> Respuesta<VistaTab> {
    con_la_abierta(&estado, |a| {
        let ultimo = a.sesion(riff).and_then(|s| s.cambios.last().cloned());
        for sesion in a_cuales(&mut a.sesion, &mut a.riffs, riff, ultimo.as_ref()) {
            // si es la afinación de todos los riffs, no toca a los que ya se corrigieron después
            if sesion.cambios.last() == ultimo.as_ref() {
                sesion.cambios.pop();
            }
        }
        guardar(a, riff)
    })
}

/// Con qué perillas suena parecido el solo, o ese riff. `null` si es muy corto.
#[tauri::command(async)]
fn tono(estado: State<Estado>, riff: Option<usize>) -> Respuesta<Option<Tono>> {
    con_la_abierta(&estado, |a| {
        let Sesion { analisis, cambios } = a.sesion(riff).context(SIN_TRAMO)?;
        let de_un_riff = riff.zip(a.riffs.as_ref()).and_then(|(cual, riffs)| riffs.get(cual));
        let veces = de_un_riff.map_or(std::slice::from_ref(&analisis.tramo), |r| &r.veces);
        Ok(a.cancion.tono(analisis, cambios, veces))
    })
}

/// La canción sin el instrumento y, en su lugar, lo que dice la tab.
#[tauri::command(async)]
fn tocar_tab(estado: State<Estado>, riff: Option<usize>) -> Respuesta<PathBuf> {
    con_la_abierta(&estado, |a| {
        let Analisis { tramo, cents, .. } = a.sesion(riff).context(SIN_TRAMO)?.analisis;
        let oidas: Vec<_> = a.tab(riff).into_iter().flat_map(|tab| tab.notas).map(|n| n.oida).collect();
        a.audios.con_guitarra("tab", &oidas, cents, tramo)
    })
}

#[tauri::command(async)]
fn improvisar(estado: State<Estado>, accion: Accion) -> Respuesta<VistaImprovisacion> {
    con_la_abierta(&estado, |a| {
        let mut resumen = a.cancion.resumen().clone();
        if let Some(tab) = a.tab(None) {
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
    let acordes = armonia.acordes.iter().map(|&acorde| VistaAcorde::de(acorde, &armonia.escala));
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
            saldria_mejor: false,
        },
    })
}

/// Una de las pistas de la canción abierta, o del ejercicio, con un clic en cada beat.
#[tauri::command(async)]
fn con_metronomo(estado: State<Estado>, pista: PathBuf) -> Respuesta<PathBuf> {
    if let Some(ejercicio) = estado.ejercicio().as_ref().filter(|e| e.tiene(&pista)) {
        return ejercicio.con_metronomo(&pista).map_err(en_palabras);
    }
    con_la_abierta(&estado, |a| {
        let carpeta = pista.parent().filter(|_| a.audios.tiene(&pista));
        agregar_metronomo(
            carpeta.context("Esa pista no es de la canción abierta.")?,
            &pista,
            &a.cancion.resumen().pulso,
        )
    })
}

/// Arma un ejercicio de una escala o un arpegio.
#[tauri::command(async)]
fn estudiar(app: AppHandle, estado: State<Estado>, pedido: Pedido) -> Respuesta<VistaEjercicio> {
    let mut ejercicio = estado.ejercicio();
    let nuevo = para_estudiar(&app).and_then(|carpeta| Ejercicio::preparar(carpeta, &pedido)).map_err(en_palabras)?;
    let vista = VistaEjercicio::de(&nuevo, &pedido);
    *ejercicio = Some(nuevo);
    Ok(vista)
}

fn para_estudiar(app: &AppHandle) -> anyhow::Result<PathBuf> {
    Ok(app.path().app_data_dir()?.join("estudio"))
}

/// Una nota sola, para oírla al elegirla. Van las muestras tal cual, en `f32` a 44100 Hz.
#[tauri::command(async)]
fn tocar_nota(nota: Nota, cents: f64) -> tauri::ipc::Response {
    let dura = nota.dur().clamp(0.6, 1.6);
    let sola = Nota { ini: 0.0, fin: dura, slide: false, ligada: false, ..nota };
    let muestras = sonar(&[sola], cents, dura + 0.1);
    tauri::ipc::Response::new(muestras.iter().flat_map(|v| (0.35 * v).to_le_bytes()).collect::<Vec<u8>>())
}

/// Entiende una afinación escrita a mano; el error dice qué tiene de malo.
#[tauri::command]
fn leer_afinacion(texto: String, octavas: i32) -> Respuesta<Afinacion> {
    afinacion_escrita(&texto, octavas).map_err(en_palabras)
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
    Riffs,
    Improvisar,
    Escalas,
}

/// Escribe la tab en `ruta`; el formato sale de la extensión.
#[tauri::command]
fn exportar_a(estado: State<Estado>, hoja: Hoja, riff: Option<usize>, ruta: PathBuf) -> Respuesta<()> {
    let formato = match ruta.extension().and_then(|e| e.to_str()) {
        Some("gp5") => Formato::Gp5,
        Some("mid") => Formato::Midi,
        Some("txt") => Formato::Texto,
        _ => return Err("Elige un nombre terminado en .gp5, .mid o .txt.".into()),
    };
    let escribir = |tab: Option<&Tab>, titulo: &str| {
        let bytes = exportar(tab.context("Todavía no hay una tab que exportar.")?, titulo, formato)?;
        std::fs::write(&ruta, bytes).with_context(|| format!("No se pudo escribir {}", ruta.display()))
    };
    match hoja {
        Hoja::Solo | Hoja::Riffs => con_la_abierta(&estado, |a| escribir(a.tab(riff).as_ref(), &a.titulo)),
        Hoja::Improvisar => {
            con_la_abierta(&estado, |a| escribir(a.improvisacion.as_ref().and_then(|i| i.tab()).as_ref(), &a.titulo))
        }
        Hoja::Escalas => {
            let titulo = ruta.file_stem().unwrap_or_default().to_string_lossy();
            escribir(estado.ejercicio().as_ref().map(|e| &e.tab), &titulo).map_err(en_palabras)
        }
    }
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

fn guardar(a: &Abierta, riff: Option<usize>) -> anyhow::Result<VistaTab> {
    let sesion = a.sesion(riff).context(SIN_TRAMO)?;
    match (riff, &a.riffs) {
        (Some(_), Some(riffs)) => a.carpeta.guardar_riffs(riffs),
        _ => a.carpeta.guardar_sesion(sesion),
    }
    .context("No se pudieron guardar los cambios")?;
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
            riffs,
            cambiar,
            conservar,
            deshacer,
            tocar_tab,
            tono,
            improvisar,
            con_metronomo,
            estudiar,
            tocar_nota,
            leer_afinacion,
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
            if let RunEvent::Ready | RunEvent::Exit = evento {
                if let Ok(biblioteca) = biblioteca(app) {
                    biblioteca.cerrar(None);
                }
                let _ = para_estudiar(app).map(std::fs::remove_dir_all);
            }
        });
}
