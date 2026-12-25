use anyhow::{Context, ensure};
use guitarpro::model::legacy::beat::{Beat, Voice};
use guitarpro::model::legacy::effects::{BendEffect, BendPoint};
use guitarpro::model::legacy::enums::{BeatStatus, BendType, NoteType, SlideType};
use guitarpro::model::legacy::headers::MeasureHeader;
use guitarpro::model::legacy::key_signature::{Duration, TimeSignature};
use guitarpro::model::legacy::measure::Measure;
use guitarpro::model::legacy::note::{Note, NoteEffect};
use guitarpro::model::legacy::song::Song;
use guitarpro::model::legacy::track::Track;

use crate::ritmo::Beat as BeatOido;
use crate::{NotaTab, Tab};

/// Las duraciones se cuentan en 24 avos de negra, donde caben fusas y tresillos sin fracciones.
const NEGRA: usize = 24;
/// Guitar Pro cuenta el tiempo en 960 avos de negra.
const TICKS_POR_NEGRA: i64 = 960;
const GUITARRA_OVERDRIVE: i32 = 29;

struct Figura {
    largo: usize,
    valor: u16,
    puntillo: bool,
    tresillo: bool,
}

const fn figura(largo: usize, valor: u16, puntillo: bool, tresillo: bool) -> Figura {
    Figura { largo, valor, puntillo, tresillo }
}

/// De la más larga a la más corta.
const FIGURAS: [Figura; 13] = [
    figura(96, 1, false, false),
    figura(72, 2, true, false),
    figura(48, 2, false, false),
    figura(36, 4, true, false),
    figura(24, 4, false, false),
    figura(18, 8, true, false),
    figura(16, 4, false, true),
    figura(12, 8, false, false),
    figura(9, 16, true, false),
    figura(8, 8, false, true),
    figura(6, 16, false, false),
    figura(4, 16, false, true),
    figura(3, 32, false, false),
];

/// Una figura escrita en la partitura.
struct Escrita<'a> {
    figura: &'static Figura,
    notas: &'a [usize],
    sigue: bool,
}

pub fn escribir(tab: &Tab, titulo: &str) -> anyhow::Result<Vec<u8>> {
    let cuerdas = tab.afinacion.cuerdas.len();
    ensure!(cuerdas <= 7, "Este formato de Guitar Pro llega hasta 7 cuerdas. Expórtala en MIDI o en texto.");
    let mut pista = Track {
        name: "Guitarra solista".into(),
        strings: tab.afinacion.cuerdas.iter().rev().zip(1..).map(|(altura, numero)| (numero, *altura as i8)).collect(),
        fret_count: 24,
        measures: Vec::new(),
        ..Track::default()
    };
    let mut encabezados = Vec::new();
    let mut inicio = TICKS_POR_NEGRA;
    for (numero, compas) in tab.compases().into_iter().enumerate() {
        let time_signature =
            TimeSignature { numerator: compas.len() as i8, denominator: negra(), ..TimeSignature::default() };
        encabezados.push(MeasureHeader {
            number: numero as u16 + 1,
            start: inicio,
            time_signature: time_signature.clone(),
            ..MeasureHeader::default()
        });
        let beats = figuras(compas).into_iter().map(|e| beat(&e, &tab.notas, cuerdas)).collect();
        pista.measures.push(Measure {
            number: numero + 1,
            start: inicio,
            time_signature,
            header_index: numero,
            voices: vec![Voice { beats, ..Voice::default() }, Voice::default()],
            ..Measure::default()
        });
        inicio += compas.len() as i64 * TICKS_POR_NEGRA;
    }
    let mut cancion = Song {
        name: titulo.into(),
        tempo: tab.pulso.bpm.round() as i16,
        measure_headers: encabezados,
        tracks: vec![pista],
        ..Song::default()
    };
    cancion.channels = canales();
    cancion.write((5, 1, 0), None).context("no se pudo escribir el Guitar Pro")
}

fn canales() -> Vec<guitarpro::audio::midi::MidiChannel> {
    (0..64)
        .map(|i| guitarpro::audio::midi::MidiChannel {
            channel: i,
            effect_channel: if i == 0 { 1 } else { i },
            instrument: if i < 2 { GUITARRA_OVERDRIVE } else { 24 },
            ..Default::default()
        })
        .collect()
}

fn negra() -> Duration {
    Duration { value: 4, ..Duration::default() }
}

/// Junta los beats enteros sostenidos y parte lo que no cabe en una sola figura.
fn figuras(compas: &[BeatOido]) -> Vec<Escrita<'_>> {
    let mut largos: Vec<(usize, &[usize], bool)> = Vec::new();
    for beat in compas {
        for evento in &beat.eventos {
            let largo = evento.largo * NEGRA / beat.division;
            if let Some((previo, notas, _)) = largos.last_mut()
                && largo == NEGRA
                && previo.is_multiple_of(NEGRA)
                && *previo < 4 * NEGRA
                && *notas == evento.notas.as_slice()
                && (evento.sigue || evento.notas.is_empty())
            {
                *previo += NEGRA;
                continue;
            }
            largos.push((largo, &evento.notas, evento.sigue));
        }
    }
    largos
        .into_iter()
        .flat_map(|(largo, notas, sigue)| {
            partir(largo).into_iter().enumerate().map(move |(i, figura)| Escrita {
                figura,
                notas,
                sigue: sigue || (i > 0 && !notas.is_empty()),
            })
        })
        .collect()
}

/// La mayor figura que deje un resto escribible, y así hasta agotar el largo.
fn partir(largo: usize) -> Vec<&'static Figura> {
    fn buscar(largo: usize) -> Option<Vec<&'static Figura>> {
        if largo == 0 {
            return Some(Vec::new());
        }
        FIGURAS.iter().filter(|f| f.largo <= largo).find_map(|f| {
            let mut resto = buscar(largo - f.largo)?;
            resto.insert(0, f);
            Some(resto)
        })
    }
    buscar(largo).unwrap_or_default()
}

fn beat(escrita: &Escrita, notas: &[NotaTab], cuerdas: usize) -> Beat {
    Beat {
        duration: Duration {
            value: escrita.figura.valor,
            dotted: escrita.figura.puntillo,
            tuplet_enters: if escrita.figura.tresillo { 3 } else { 1 },
            tuplet_times: if escrita.figura.tresillo { 2 } else { 1 },
            ..Duration::default()
        },
        status: if escrita.notas.is_empty() { BeatStatus::Rest } else { BeatStatus::Normal },
        notes: escrita.notas.iter().map(|&i| nota(i, notas, escrita.sigue, cuerdas)).collect(),
        ..Beat::default()
    }
}

fn nota(i: usize, notas: &[NotaTab], sigue: bool, cuerdas: usize) -> Note {
    let n = &notas[i];
    // Guitar Pro anota el ligado y el slide en la nota de donde salen, no en la que llegan
    let siguiente = notas.get(i + 1).filter(|s| s.cuerda == n.cuerda && !sigue);
    let effect = NoteEffect {
        vibrato: n.oida.vibrato,
        hammer: siguiente.is_some_and(|s| s.oida.ligada),
        slides: if siguiente.is_some_and(|s| s.oida.slide) { vec![SlideType::LegatoSlideTo] } else { Vec::new() },
        bend: (n.oida.bend > 0.0 && !sigue).then(|| bend(n)),
        ..NoteEffect::default()
    };
    Note {
        value: n.traste as i16,
        string: (cuerdas - n.cuerda) as i8,
        kind: if sigue { NoteType::Tie } else { NoteType::Normal },
        effect,
        ..Note::default()
    }
}

/// Guitar Pro describe el bend con puntos en 12 posiciones y alturas en cuartos de tono.
fn bend(n: &NotaTab) -> BendEffect {
    let suelta = n.oida.suelta_el_bend();
    let cuartos = (n.oida.bend * 2.0).round() as i8;
    let tope = n.oida.curva.iter().map(|p| p.1).fold(0.0, f64::max);
    let posicion = |segundos: f64| (segundos / n.oida.dur() * 12.0).round() as u8;
    let primero_sobre =
        |fraccion: f64| n.oida.curva.iter().find(|p| p.1 >= fraccion * tope).map_or(6, |p| posicion(p.0));
    let llega = primero_sobre(0.9).clamp(1, 11);
    let punto = |position: u8, value: i8| BendPoint { position, value, vibrato: false };
    let mut points = vec![punto(0, 0)];
    if suelta {
        points.push(punto(llega, cuartos));
        let baja = n.oida.curva.iter().rev().find(|p| p.1 >= 0.9 * tope).map_or(llega, |p| posicion(p.0)).min(11);
        if baja > llega {
            points.push(punto(baja, cuartos));
        }
        points.push(punto(12, 0));
    } else {
        let parte = primero_sobre(0.15).min(llega - 1);
        if parte > 0 {
            points.push(punto(parte, 0));
        }
        points.extend([punto(llega, cuartos), punto(12, cuartos)]);
    }
    BendEffect {
        kind: if suelta { BendType::BendRelease } else { BendType::Bend },
        value: cuartos as i16 * 25,
        points,
        ..BendEffect::default()
    }
}
