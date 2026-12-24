//! El modo para improvisar: la armonía con tus correcciones y la frase que estás practicando.

use nucleo::{
    Afinacion, Analisis, Armonia, Arreglo, Cambio, Pedido, Posicion, Resumen, Tab, Tramo, afinacion_por_clave,
    corregir, inventar,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Improvisacion {
    /// Con qué afinación vas a tocar tú, si no es la de la canción.
    afinacion: Option<Afinacion>,
    ajustes: Vec<Ajuste>,
    idea: Option<Idea>,
}

/// Una frase inventada, tal como salió.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Idea {
    pub analisis: Analisis,
    pub posicion: Posicion,
    semilla: u64,
}

/// Se deshacen en orden, sean de un acorde o de una nota de la frase.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Ajuste {
    Armonia(Arreglo),
    Nota(Cambio),
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "tipo", rename_all = "lowercase")]
pub enum Accion {
    Abrir,
    /// Otra frase para esos compases, en esa posición del mástil.
    Idear {
        tramo: Tramo,
        posicion: Posicion,
    },
    Quitar,
    Afinar {
        clave: String,
    },
    Ajustar {
        ajuste: Ajuste,
    },
    Deshacer,
}

impl Improvisacion {
    pub fn hacer(&mut self, accion: Accion, resumen: &Resumen) {
        match accion {
            Accion::Abrir => {}
            Accion::Idear { tramo, posicion } => {
                let semilla = self.idea.as_ref().map_or(0, |idea| idea.semilla + 1);
                self.idear(tramo, posicion, semilla, resumen);
            }
            Accion::Quitar => {
                self.olvidar_correcciones_de_la_frase();
                self.idea = None;
            }
            Accion::Afinar { clave } => {
                self.afinacion = afinacion_por_clave(&clave);
                // la misma idea, buscada de nuevo en las cuerdas nuevas
                if let Some(Idea { analisis, posicion, semilla }) = self.idea.take() {
                    self.idear(analisis.tramo, posicion, semilla, resumen);
                }
            }
            Accion::Ajustar { ajuste } => self.ajustes.push(ajuste),
            Accion::Deshacer => {
                self.ajustes.pop();
            }
        }
    }

    fn idear(&mut self, tramo: Tramo, posicion: Posicion, semilla: u64, resumen: &Resumen) {
        self.olvidar_correcciones_de_la_frase();
        let analisis = inventar(&Pedido {
            armonia: &self.armonia(resumen),
            motivos: &resumen.motivos,
            pulso: &resumen.pulso,
            afinacion: self.afinacion(resumen),
            cents: resumen.cents,
            tramo,
            posicion,
            semilla,
        });
        self.idea = Some(Idea { analisis, posicion, semilla });
    }

    fn olvidar_correcciones_de_la_frase(&mut self) {
        self.ajustes.retain(|a| matches!(a, Ajuste::Armonia(_)));
    }

    pub fn idea(&self) -> Option<&Idea> {
        self.idea.as_ref()
    }

    pub fn ajustes(&self) -> usize {
        self.ajustes.len()
    }

    pub fn afinacion<'a>(&'a self, resumen: &'a Resumen) -> &'a Afinacion {
        self.afinacion.as_ref().unwrap_or(&resumen.afinacion)
    }

    pub fn armonia(&self, resumen: &Resumen) -> Armonia {
        let arreglos = self.ajustes.iter().filter_map(|a| match a {
            Ajuste::Armonia(arreglo) => Some(arreglo.clone()),
            Ajuste::Nota(_) => None,
        });
        resumen.armonia.con(&arreglos.collect::<Vec<_>>())
    }

    /// La frase con tus correcciones. Sus segundos parten en 0 al empezar la frase.
    pub fn tab(&self) -> Option<Tab> {
        let cambios = self.ajustes.iter().filter_map(|a| match a {
            Ajuste::Nota(cambio) => Some(cambio.clone()),
            Ajuste::Armonia(_) => None,
        });
        self.idea.as_ref().map(|idea| corregir(&idea.analisis, &cambios.collect::<Vec<_>>()))
    }
}

#[cfg(test)]
mod pruebas {
    use nucleo::{Acorde, Clase, posiciones};
    use serde_json::json;

    use super::*;
    use crate::biblioteca::pruebas::resumen;

    fn accion(valor: serde_json::Value) -> Accion {
        serde_json::from_value(valor).expect("así las manda la ventana")
    }

    fn con_frase(resumen: &Resumen) -> Improvisacion {
        let mut improvisacion = Improvisacion::default();
        let posicion = posiciones(&resumen.armonia.escala, &resumen.afinacion.cuerdas)[1];
        let tramo = Tramo { desde: 0.0, hasta: 8.0 };
        improvisacion.hacer(Accion::Idear { tramo, posicion }, resumen);
        improvisacion
    }

    #[test]
    fn deshacer_va_en_orden_y_otra_frase_no_borra_los_acordes_corregidos() {
        let resumen = resumen();
        let mut i = con_frase(&resumen);
        let notas = i.tab().unwrap().notas.len();
        i.hacer(accion(json!({ "tipo": "ajustar", "ajuste": { "tipo": "borrar", "nota": 0 } })), &resumen);
        let acorde = json!({ "tipo": "acorde", "t": 0.5, "raiz": 2, "clase": "menor", "en_toda": false });
        i.hacer(accion(json!({ "tipo": "ajustar", "ajuste": acorde })), &resumen);
        assert_eq!(i.tab().unwrap().notas.len(), notas - 1);
        let Acorde { raiz, clase, .. } = i.armonia(&resumen).acordes[0];
        assert_eq!((raiz, clase), (2, Clase::Menor));

        i.hacer(accion(json!({ "tipo": "deshacer" })), &resumen);
        assert_eq!(i.armonia(&resumen), resumen.armonia);
        assert_eq!(i.tab().unwrap().notas.len(), notas - 1);

        i.hacer(accion(json!({ "tipo": "ajustar", "ajuste": acorde })), &resumen);
        let antes = i.idea().cloned().unwrap();
        i.hacer(Accion::Idear { tramo: antes.analisis.tramo, posicion: antes.posicion }, &resumen);
        assert_ne!(i.idea(), Some(&antes));
        assert_eq!(i.armonia(&resumen).acordes[0].clase, Clase::Menor);
        assert_eq!(i.ajustes(), 1);
    }

    #[test]
    fn con_otra_afinacion_la_frase_sigue_en_su_posicion() {
        let resumen = resumen();
        let mut i = con_frase(&resumen);
        let caja = i.idea().unwrap().posicion;
        i.hacer(accion(json!({ "tipo": "afinar", "clave": "drop-c" })), &resumen);
        assert_eq!(i.afinacion(&resumen).clave, "drop-c");
        assert!(i.tab().unwrap().notas.iter().all(|n| (caja.desde..=caja.hasta).contains(&n.traste)));
    }

    #[test]
    fn se_guarda_y_se_retoma_igual() {
        let resumen = resumen();
        let mut i = con_frase(&resumen);
        let escala = json!({ "tipo": "escala", "escala": { "tonica": 4, "modo": "frigio" } });
        i.hacer(accion(json!({ "tipo": "ajustar", "ajuste": escala })), &resumen);
        i.hacer(accion(json!({ "tipo": "ajustar", "ajuste": { "tipo": "mover", "nota": 1, "cuerda": 3 } })), &resumen);
        let guardada = serde_json::to_vec(&i).unwrap();
        assert_eq!(serde_json::from_slice::<Improvisacion>(&guardada).unwrap(), i);
    }
}
