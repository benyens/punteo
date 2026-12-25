//! De las pistas de una canción a la tab de un solo de guitarra.
//!
//! ```text
//! let resumen  = escuchar(&pistas)?;               // una vez: afinación, pulso, quién lleva los solos
//! let cancion  = Cancion::nueva(instrumento, pista, resumen);
//! let analisis = cancion.transcribir(tramo, None); // las notas de un tramo; no se modifica nunca
//! let tab      = corregir(&analisis, &cambios);    // cuerda y traste, con los cambios de la persona
//! let bytes    = exportar(&tab, "Título", Formato::Gp5)?;
//! ```
//!
//! No toca disco, red ni ventana.

mod acordes;
mod afinacion;
mod armonia;
mod correcciones;
mod digitacion;
mod estudio;
mod exportar;
mod frases;
mod golpes;
mod ligados;
mod mastil;
mod melodia;
mod modelos;
mod motivos;
mod nota;
mod oido;
mod polifonia;
mod repaso;
mod riffs;
mod ritmo;
mod senal;
mod solistas;
mod solo;
mod sonido;
mod tono;

use serde::{Deserialize, Serialize};

pub use afinacion::{
    Afinacion, Confianza, conocidas as afinaciones, escrita as afinacion_escrita, por_clave as afinacion_por_clave,
};
pub use armonia::{Acorde, Armonia, Arreglo, Clase, Escala, Modo, Papel, nombres, papeles};
pub use correcciones::{Cambio, corregir};
pub use estudio::{Dibujo, Estudio, Grado, Leccion, Material};
pub use exportar::{Formato, exportar};
pub use frases::{Pedido, inventar};
pub use mastil::{Posicion, posiciones};
pub use motivos::{Golpe, Motivo};
pub use nota::{Nota, nombre};
pub use oido::{Oido, Oyente};
pub use ritmo::Pulso;
pub use sonido::{acompanar, clic, sonar};

use afinacion::Bajo;
use golpes::Golpes;
use modelos::{Activaciones, Cuerdas};
use ritmo::Beat;
pub use senal::remuestrear;
use senal::rms;
use solo::Curva;
pub use tono::{Delay, Perilla, Tono};

pub const SR: u32 = 44100;
/// Sube cada vez que las guitarras se oyen mejor, para ofrecer sacar de nuevo lo que se sacó antes.
pub const OIDO: u32 = 2;
const SR_NOTAS: u32 = 22050;

/// Las seis pistas de una canción separada, en mono a 44100 Hz y del mismo largo.
pub struct Pistas {
    pub guitarra: Vec<f32>,
    pub bajo: Vec<f32>,
    pub bateria: Vec<f32>,
    pub voz: Vec<f32>,
    pub piano: Vec<f32>,
    pub otras: Vec<f32>,
}

/// Quién toca el solo. La tab sale siempre para guitarra.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Instrumento {
    #[default]
    Guitarra,
    /// Lo que no cae en otra pista: saxo, trompeta, clarinete, y también un vibráfono o un violín.
    Vientos,
    Piano,
    Voz,
}

impl Instrumento {
    pub const TODOS: [Self; 4] = [Self::Guitarra, Self::Vientos, Self::Piano, Self::Voz];

    /// El mismo nombre con que se guarda.
    pub fn clave(self) -> &'static str {
        match self {
            Self::Guitarra => "guitarra",
            Self::Vientos => "vientos",
            Self::Piano => "piano",
            Self::Voz => "voz",
        }
    }
}

impl Pistas {
    pub fn de(&self, instrumento: Instrumento) -> &[f32] {
        match instrumento {
            Instrumento::Guitarra => &self.guitarra,
            Instrumento::Vientos => &self.otras,
            Instrumento::Piano => &self.piano,
            Instrumento::Voz => &self.voz,
        }
    }

    fn mezcla(&self) -> Vec<f32> {
        (0..self.guitarra.len())
            .map(|i| self.guitarra[i] + self.bajo[i] + self.bateria[i] + self.voz[i] + self.piano[i] + self.otras[i])
            .collect()
    }

    /// Lo que arma los acordes: sin batería, y sin una voz que pasa por notas de afuera.
    fn con_altura(&self) -> Vec<f32> {
        (0..self.guitarra.len()).map(|i| self.guitarra[i] + self.bajo[i] + self.piano[i] + self.otras[i]).collect()
    }
}

/// Un pedazo de la canción, en segundos.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tramo {
    pub desde: f64,
    pub hasta: f64,
}

/// Lo que se sabe de la canción entera. Escucharla completa es lo que permite deducir la afinación:
/// un solo agudo no dice nada de la sexta cuerda.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(from = "ResumenGuardado")]
pub struct Resumen {
    /// La de la guitarra de la canción, o la estándar si no hay.
    pub afinacion: Afinacion,
    /// Cuánto está corrida la grabación respecto de La 440.
    pub cents: f64,
    pub pulso: Pulso,
    /// Los instrumentos que suenan. El primero es el que más parece llevar el solo.
    pub partes: Vec<Parte>,
    pub armonia: Armonia,
    /// Compases de una melodía de la canción que sirven de idea para una frase.
    pub motivos: Vec<Motivo>,
}

/// Lo que hace un instrumento en la canción.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Parte {
    pub instrumento: Instrumento,
    /// Tramos donde lleva la melodía y nadie canta encima.
    pub posibles_solos: Vec<Tramo>,
    /// Su melodía a grandes rasgos: altura MIDI cada décima de segundo.
    pub contorno: Vec<Option<f32>>,
}

/// Las primeras versiones solo escuchaban la guitarra.
#[derive(Deserialize)]
struct ResumenGuardado {
    afinacion: Afinacion,
    cents: f64,
    pulso: Pulso,
    #[serde(default)]
    partes: Vec<Parte>,
    #[serde(default)]
    posibles_solos: Vec<Tramo>,
    #[serde(default)]
    contorno: Vec<Option<f32>>,
    armonia: Armonia,
    motivos: Vec<Motivo>,
}

impl From<ResumenGuardado> for Resumen {
    fn from(r: ResumenGuardado) -> Self {
        let ResumenGuardado { afinacion, cents, pulso, mut partes, posibles_solos, contorno, armonia, motivos } = r;
        if partes.is_empty() {
            partes.push(Parte { instrumento: Instrumento::Guitarra, posibles_solos, contorno });
        }
        Self { afinacion, cents, pulso, partes, armonia, motivos }
    }
}

/// Se hace una sola vez por canción.
pub fn escuchar(pistas: &Pistas) -> anyhow::Result<Resumen> {
    let mezcla = pistas.mezcla();
    let dur = mezcla.len() as f64 / SR as f64;
    anyhow::ensure!(dur > 2.0, "El audio dura menos de dos segundos.");
    let suenan = solistas::que_suenan(pistas, rms(&mezcla));
    anyhow::ensure!(!suenan.is_empty(), "No encontré un instrumento que lleve una melodía en esta canción.");
    let guitarra = suenan.iter().find(|s| s.instrumento == Instrumento::Guitarra);
    let (cents, _) = guitarra.unwrap_or(&suenan[0]).curva.cents();
    let (beats, unos) = modelos::pulso(&mezcla, SR)?;
    let pulso = Pulso::de(&beats, &unos, dur);
    let acompanamiento = Activaciones::de(&remuestrear(&pistas.con_altura(), SR, SR_NOTAS), cents);
    let mut motivos = Vec::new();
    let mut afinacion = afinacion_por_clave("estandar").expect("es una de las conocidas");
    for suena in &suenan {
        if suena.instrumento != Instrumento::Guitarra {
            motivos.extend(motivos::sacar(&motivos::cantar(&suena.curva, cents), &pulso));
            continue;
        }
        let guitarra22 = remuestrear(&pistas.guitarra, SR, SR_NOTAS);
        let activaciones = Activaciones::de(&guitarra22, cents);
        let golpes = Golpes::de(&activaciones, &suena.curva, &guitarra22);
        let notas = solo::transcribir(&suena.curva, &activaciones, &golpes, &guitarra22, cents);
        motivos.extend(motivos::sacar(&notas, &pulso));
        let bajo = Bajo::de(&pistas.bajo, SR, cents);
        afinacion = afinacion::deducir(&acordes::oidas(&Cuerdas::de(&guitarra22, cents)), &bajo);
    }
    Ok(Resumen {
        afinacion,
        cents,
        armonia: Armonia::oir(&acompanamiento, &pulso, dur),
        pulso,
        partes: solistas::partes(&suenan),
        motivos,
    })
}

/// Una canción ya escuchada, lista para sacarle tramos a uno de sus instrumentos.
pub struct Cancion {
    instrumento: Instrumento,
    pista: Vec<f32>,
    resumen: Resumen,
}

impl Cancion {
    /// `pista`: la de ese instrumento, en mono a 44100 Hz.
    pub fn nueva(instrumento: Instrumento, pista: Vec<f32>, resumen: Resumen) -> Self {
        Self { instrumento, pista, resumen }
    }

    pub fn instrumento(&self) -> Instrumento {
        self.instrumento
    }

    pub fn resumen(&self) -> &Resumen {
        &self.resumen
    }

    pub fn dur(&self) -> f64 {
        self.pista.len() as f64 / SR as f64
    }

    /// Los pedazos de guitarra que se repiten, en el orden en que aparecen. `elegida`: como en
    /// [`Cancion::transcribir`].
    pub fn riffs(&self, elegida: Option<&Afinacion>) -> Vec<Riff> {
        let cuerdas = Cuerdas::de(&remuestrear(&self.pista, SR, SR_NOTAS), self.resumen.cents);
        let pulso = &self.resumen.pulso;
        riffs::repetidos(&cuerdas, pulso)
            .into_iter()
            .map(|repetido| {
                let tramo = |parte: usize| Tramo {
                    desde: pulso.segundo(parte as f64),
                    hasta: pulso.segundo((parte + repetido.largo) as f64),
                };
                Riff {
                    veces: repetido.veces.iter().map(|b| tramo(*b)).collect(),
                    analisis: self.transcribir(tramo(repetido.veces[repetido.modelo]), elegida),
                }
            })
            .collect()
    }

    /// Con qué perillas suena parecido lo que se transcribió. `veces` son los tramos donde se toca eso mismo: mientras más
    /// haya para oír, mejor. `None` si aun así es muy corto.
    pub fn tono(&self, analisis: &Analisis, cambios: &[Cambio], veces: &[Tramo]) -> Option<Tono> {
        const SOBRA: f64 = 60.0;
        let dur = analisis.tramo.hasta - analisis.tramo.desde;
        let notas = corregir(analisis, cambios).notas;
        let (mut x, mut todas) = (Vec::new(), Vec::new());
        for (vez, k) in veces.iter().zip(0..).take(1 + (SOBRA / dur) as usize) {
            let desde = ((vez.desde.max(0.0) * SR as f64) as usize).min(self.pista.len());
            let hasta = desde + (dur * SR as f64) as usize;
            x.extend_from_slice(&self.pista[desde..hasta.min(self.pista.len())]);
            let antes = k as f64 * dur;
            todas.extend(notas.iter().map(|n| Nota {
                ini: n.oida.ini + antes,
                fin: n.oida.fin + antes,
                ..n.oida.clone()
            }));
        }
        tono::leer(&remuestrear(&x, SR, SR_NOTAS), &todas, &analisis.pulso, analisis.cents)
    }

    /// Las notas de un tramo. Los segundos del resultado parten en `tramo.desde`. `elegida` manda sobre la afinación
    /// que se dedujo: de su cuerda más grave depende hasta dónde hay que oír.
    pub fn transcribir(&self, tramo: Tramo, elegida: Option<&Afinacion>) -> Analisis {
        let desde = tramo.desde.clamp(0.0, self.dur() - 1.0);
        let tramo = Tramo { desde, hasta: tramo.hasta.clamp(desde + 1.0, self.dur()) };
        let muestra = |t: f64| (t * SR as f64) as usize;
        let x = &self.pista[muestra(tramo.desde)..muestra(tramo.hasta).min(self.pista.len())];
        let x22 = remuestrear(x, SR, SR_NOTAS);
        let cuadros = solo::cuadros(x, SR);
        let afinacion = match (elegida, self.instrumento) {
            (Some(elegida), _) => elegida.clone(),
            (None, Instrumento::Guitarra) => self.resumen.afinacion.clone(),
            // pasarlo a guitarra ya es cambiarlo: no hay por qué heredarle una afinación rara
            _ => afinacion_por_clave("estandar").expect("es una de las conocidas"),
        };
        let mas_grave = afinacion.cuerdas[0] - 1;
        let curva = Curva::creible(&cuadros, mas_grave);
        // la medida del propio tramo es más fina, si es pareja y no contradice a la canción
        let (del_tramo, pareja) = curva.cents();
        let cents =
            if pareja > 0.45 && (del_tramo - self.resumen.cents).abs() < 25.0 { del_tramo } else { self.resumen.cents };
        let activaciones = Activaciones::de(&x22, cents);
        let (notas, octavas) = match self.instrumento {
            Instrumento::Guitarra => {
                let golpes = Golpes::de(&activaciones, &curva, &x22);
                let solo = solo::transcribir(&curva, &activaciones, &golpes, &x22, cents);
                let mut notas = acordes::juntar(solo, &Cuerdas::de(&x22, cents), mas_grave);
                ligados::marcar(&mut notas, &x22, cents);
                (notas, 0)
            }
            Instrumento::Piano => mastil::acomodar(polifonia::piano(&activaciones, mas_grave), &afinacion.cuerdas),
            Instrumento::Vientos | Instrumento::Voz => {
                mastil::acomodar(melodia::transcribir(&cuadros, &activaciones, cents), &afinacion.cuerdas)
            }
        };
        Analisis {
            oido: OIDO,
            instrumento: self.instrumento,
            notas,
            octavas,
            afinacion,
            cuerdas: Vec::new(),
            pulso: self.resumen.pulso.recortar(tramo.desde, tramo.hasta),
            cents,
            tramo,
        }
    }
}

/// Un pedazo de guitarra que se repite.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Riff {
    /// Dónde se toca, en orden.
    pub veces: Vec<Tramo>,
    /// Las notas de la vez que más se parece a las demás.
    pub analisis: Analisis,
}

/// Lo que se oyó en un tramo. Es el original: las correcciones van aparte.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Analisis {
    pub tramo: Tramo,
    #[serde(default)]
    pub instrumento: Instrumento,
    pub notas: Vec<Nota>,
    /// Cuántas octavas hubo que subirlo, o bajarlo si es negativo, para que quepa en el mástil.
    #[serde(default)]
    pub octavas: i32,
    /// La cuerda de cada nota, si ya viene decidida. Vacío cuando hay que deducirlas.
    #[serde(default)]
    pub cuerdas: Vec<usize>,
    pub afinacion: Afinacion,
    pub pulso: Pulso,
    /// Cuánto está corrida la grabación respecto de La 440.
    pub cents: f64,
    /// Con qué [`OIDO`] se sacó.
    #[serde(default)]
    pub oido: u32,
}

impl Analisis {
    /// Una versión anterior la sacó peor de lo que saldría ahora.
    pub fn saldria_mejor(&self) -> bool {
        self.instrumento == Instrumento::Guitarra && self.oido < OIDO
    }
}

/// Una nota con su lugar en el mástil.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NotaTab {
    /// Para referirse a ella en un [`Cambio`]. No cambia aunque se agreguen o borren otras.
    pub id: usize,
    #[serde(flatten)]
    pub oida: Nota,
    /// 0 es la más grave.
    pub cuerda: usize,
    pub traste: i32,
}

pub struct Tab {
    pub notas: Vec<NotaTab>,
    pub afinacion: Afinacion,
    pub pulso: Pulso,
    beats: Vec<Beat>,
}

impl Tab {
    /// Los beats de cada compás.
    fn compases(&self) -> Vec<&[Beat]> {
        let mut limites: Vec<usize> = self.pulso.unos.iter().copied().filter(|u| *u < self.beats.len()).collect();
        limites.push(self.beats.len());
        limites.windows(2).map(|p| &self.beats[p[0]..p[1]]).collect()
    }
}
