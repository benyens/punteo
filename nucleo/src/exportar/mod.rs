//! Llevar la tab a otros programas.

mod gp5;
mod midi;
mod texto;

use crate::Tab;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Formato {
    /// Guitar Pro 5; lo abren Guitar Pro, TuxGuitar y Songsterr.
    Gp5,
    /// Como se tocó, sin cuantizar, con los bends como rueda de tono.
    Midi,
    Texto,
}

pub fn exportar(tab: &Tab, titulo: &str, formato: Formato) -> anyhow::Result<Vec<u8>> {
    match formato {
        Formato::Gp5 => gp5::escribir(tab, titulo),
        Formato::Midi => Ok(midi::escribir(tab)),
        Formato::Texto => Ok(texto::escribir(tab, titulo).into_bytes()),
    }
}
