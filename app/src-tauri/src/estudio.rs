//! El modo para aprender escalas: el ejercicio que se está practicando y con qué suena.

use std::path::{Path, PathBuf};

use anyhow::Context;
use nucleo::{
    Analisis, Estudio, Leccion, Posicion, Pulso, Tab, acompanar, afinacion_por_clave, corregir, posiciones, sonar,
};
use serde::Deserialize;

use crate::audio;
use crate::biblioteca::mezcla;

#[derive(Clone, Debug, Deserialize)]
pub struct Pedido {
    #[serde(flatten)]
    pub estudio: Estudio,
    /// Se practica en la posición de la escala que parta más cerca de este traste.
    desde: i32,
    afinacion: String,
}

/// Un ejercicio listo para practicar. Sus audios viven en una carpeta propia mientras la app está abierta.
pub struct Ejercicio {
    carpeta: PathBuf,
    pub tab: Tab,
    pub leccion: Leccion,
    pub posiciones: Vec<Posicion>,
    pub posicion: usize,
    /// La guitarra tocándolo sobre los acordes, y los acordes solos.
    pub completo: PathBuf,
    pub fondo: PathBuf,
}

impl Ejercicio {
    pub fn preparar(carpeta: PathBuf, pedido: &Pedido) -> anyhow::Result<Self> {
        let afinacion = afinacion_por_clave(&pedido.afinacion).context("No conozco esa afinación.")?;
        let posiciones = posiciones(&pedido.estudio.escala(), &afinacion.cuerdas);
        let lejos = |i: &usize| (posiciones[*i].desde - pedido.desde).abs();
        let posicion = (0..posiciones.len()).min_by_key(lejos).context("Esa escala no cabe en el mástil.")?;
        let leccion = pedido.estudio.leccion(&afinacion, posiciones[posicion]);
        std::fs::create_dir_all(&carpeta)?;

        let Leccion { analisis: Analisis { notas, tramo, .. }, acordes } = &leccion;
        let escribir = |ruta: &Path, volumen: f32| {
            let guitarra = sonar(notas, 0.0, tramo.hasta);
            let acordes = acompanar(acordes, tramo.hasta);
            let suma = guitarra.iter().zip(acordes).map(|(g, a)| 0.7 * a + volumen * g);
            audio::escribir_wav(ruta, &suma.flat_map(|v| [v, v]).collect::<Vec<_>>())
        };
        let fondo = mezcla(&carpeta, "fondo", acordes, |ruta| escribir(ruta, 0.0));
        let completo = mezcla(&carpeta, "ejercicio", &(acordes, notas), |ruta| escribir(ruta, 0.55));
        let que = "No se pudo preparar el audio del ejercicio";
        Ok(Self {
            tab: corregir(&leccion.analisis, &[]),
            completo: completo.context(que)?,
            fondo: fondo.context(que)?,
            leccion,
            posiciones,
            posicion,
            carpeta,
        })
    }

    pub fn tiene(&self, archivo: &Path) -> bool {
        archivo.parent() == Some(&*self.carpeta)
    }

    pub fn con_metronomo(&self, pista: &Path) -> anyhow::Result<PathBuf> {
        con_metronomo(&self.carpeta, pista, &self.tab.pulso)
    }
}

/// La pista con un clic en cada beat. Va mezclado en el audio para que caiga justo a cualquier velocidad.
pub fn con_metronomo(carpeta: &Path, pista: &Path, pulso: &Pulso) -> anyhow::Result<PathBuf> {
    mezcla(carpeta, "metronomo", &pista, |ruta| audio::sumar_metronomo(pista, ruta, pulso))
        .context("No se pudo agregar el metrónomo")
}

#[cfg(test)]
mod pruebas {
    use serde_json::json;

    use super::*;

    #[test]
    fn deja_los_audios_del_ejercicio_y_solo_los_ultimos() {
        let carpeta = tempfile::tempdir().unwrap();
        let ruta = carpeta.path().join("estudio");
        let preparar = |desde: i32| {
            let pedido = json!({
                "tonica": 9, "material": { "escala": "pentatonicamenor" }, "dibujo": "terceras", "semilla": 1,
                "desde": desde, "afinacion": "estandar",
            });
            Ejercicio::preparar(ruta.clone(), &serde_json::from_value(pedido).unwrap()).unwrap()
        };
        let primero = preparar(5);
        assert_eq!(primero.posiciones[primero.posicion], Posicion { desde: 4, hasta: 8 });
        let con_clic = primero.con_metronomo(&primero.completo).unwrap();
        assert!(primero.tiene(&con_clic) && con_clic.exists());
        let otro = preparar(12);
        assert!(otro.completo.exists() && !primero.completo.exists());
        let dura = |archivo: &Path| audio::leer(archivo).unwrap().len();
        assert_eq!(dura(&otro.completo), dura(&otro.fondo));
    }
}
