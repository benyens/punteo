//! Separa una canción en seis pistas.
//!
//! El trabajo lo hace BSRoformer.cpp sobre ggml, que en un Mac usa la GPU por Metal. Todo el código
//! inseguro del proyecto está en este archivo.

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

use anyhow::{Context, ensure};

const PISTAS: usize = 6;

/// Pistas en estéreo intercalado a 44100 Hz, del mismo largo que la entrada.
pub struct Separadas {
    pub bajo: Vec<f32>,
    pub bateria: Vec<f32>,
    pub otras: Vec<f32>,
    pub voz: Vec<f32>,
    pub guitarra: Vec<f32>,
    pub piano: Vec<f32>,
}

/// Para mirar cómo va, o cancelar, desde otro hilo.
#[derive(Default)]
pub struct Avance {
    porcentaje: AtomicU32,
    cancelado: AtomicBool,
}

impl Avance {
    pub fn porcentaje(&self) -> u32 {
        self.porcentaje.load(Relaxed)
    }

    pub fn cancelar(&self) {
        self.cancelado.store(true, Relaxed);
    }
}

unsafe extern "C" {
    fn separador_separar(
        modelo: *const c_char,
        entrada: *const f32,
        cuadros: usize,
        salida: *mut f32,
        pistas: c_int,
        contexto: *const c_void,
        avance: extern "C" fn(*const c_void, f32),
        cancelar: extern "C" fn(*const c_void) -> bool,
        error: *mut c_char,
        largo_error: usize,
    ) -> c_int;
}

extern "C" fn al_avanzar(contexto: *const c_void, parte: f32) {
    // SAFETY: `contexto` es el `&Avance` que entrega `separar`, vivo mientras dura la llamada, y sus
    // campos son atómicos, así que se puede tocar desde los hilos de C++.
    let avance = unsafe { &*contexto.cast::<Avance>() };
    avance.porcentaje.store((parte.clamp(0.0, 1.0) * 100.0) as u32, Relaxed);
}

extern "C" fn hay_que_cancelar(contexto: *const c_void) -> bool {
    // SAFETY: igual que en `al_avanzar`.
    unsafe { &*contexto.cast::<Avance>() }.cancelado.load(Relaxed)
}

/// `audio`: estéreo intercalado a 44100 Hz. Devuelve `None` si se canceló.
pub fn separar(modelo: &Path, audio: &[f32], avance: &Avance) -> anyhow::Result<Option<Separadas>> {
    ensure!(!audio.is_empty() && audio.len().is_multiple_of(2), "el audio tiene que ser estéreo intercalado");
    let ruta = CString::new(modelo.to_str().context("la ruta del modelo no es UTF-8")?)?;
    let mut salida = vec![0f32; PISTAS * audio.len()];
    let mut error: [c_char; 512] = [0; 512];
    // SAFETY: los punteros apuntan a memoria del largo que se declara y viven más que la llamada, que
    // termina antes de volver. El puente deja `error` siempre terminado en cero.
    let codigo = unsafe {
        separador_separar(
            ruta.as_ptr(),
            audio.as_ptr(),
            audio.len() / 2,
            salida.as_mut_ptr(),
            PISTAS as c_int,
            std::ptr::from_ref(avance).cast(),
            al_avanzar,
            hay_que_cancelar,
            error.as_mut_ptr(),
            error.len(),
        )
    };
    match codigo {
        0 => {
            avance.porcentaje.store(100, Relaxed);
            // el modelo no guarda los nombres: este orden viene de su configuración
            let mut pistas = salida.chunks_exact(audio.len()).map(<[f32]>::to_vec);
            let mut siguiente = || pistas.next().expect("seis pistas");
            Ok(Some(Separadas {
                bajo: siguiente(),
                bateria: siguiente(),
                otras: siguiente(),
                voz: siguiente(),
                guitarra: siguiente(),
                piano: siguiente(),
            }))
        }
        1 => Ok(None),
        // SAFETY: `error` es un arreglo propio, terminado en cero.
        _ => anyhow::bail!("{}", unsafe { CStr::from_ptr(error.as_ptr()) }.to_string_lossy()),
    }
}
