use serde::{Deserialize, Serialize};

const NOMBRES: [&str; 12] = ["C", "C#", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B"];

/// Nombre de una altura MIDI, sin octava.
pub fn nombre(midi: i32) -> &'static str {
    NOMBRES[midi.rem_euclid(12) as usize]
}

pub fn nombre_con_octava(midi: i32) -> String {
    format!("{}{}", nombre(midi), midi.div_euclid(12) - 1)
}

/// Una nota tal como se oyó. Todavía no dice en qué cuerda.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Nota {
    /// Segundos desde el inicio del tramo.
    pub ini: f64,
    pub fin: f64,
    /// Donde pisa el dedo, sin contar el bend.
    pub midi: i32,
    /// De 0 a 1, qué tan seguro está el detector.
    pub fuerza: f64,
    /// Hammer-on o pull-off: llega sin golpe de púa.
    pub ligada: bool,
    /// Llega deslizando desde la nota anterior.
    pub slide: bool,
    pub vibrato: bool,
    /// Semitonos que sube el bend; 0 si no hay.
    pub bend: f64,
    /// La altura medida durante el bend: (segundos desde `ini`, semitonos).
    pub curva: Vec<(f64, f64)>,
}

impl Nota {
    pub fn nueva(ini: f64, fin: f64, midi: i32) -> Self {
        Self { ini, fin, midi, fuerza: 1.0, ligada: false, slide: false, vibrato: false, bend: 0.0, curva: Vec::new() }
    }

    pub fn dur(&self) -> f64 {
        self.fin - self.ini
    }

    /// La altura que se oye en el primer instante, contando el bend.
    pub fn suena_al_partir(&self) -> f64 {
        self.midi as f64 + self.curva.first().map_or(0.0, |(_, semitonos)| *semitonos)
    }

    pub fn suena_al_terminar(&self) -> f64 {
        self.midi as f64 + self.curva.last().map_or(0.0, |(_, semitonos)| *semitonos)
    }

    /// El bend termina de vuelta en la nota pisada.
    pub fn suelta_el_bend(&self) -> bool {
        self.curva.last().is_some_and(|(_, semitonos)| *semitonos < 0.4 * self.bend)
    }
}
