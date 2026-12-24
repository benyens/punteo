use crate::Tab;
use crate::senal::interpolar;

const TICKS_POR_BEAT: f64 = 480.0;
/// Semitonos que cubre la rueda de tono hacia cada lado.
const RANGO: f64 = 12.0;

/// MIDI de una pista, con la grilla del DAW calzada a los beats de la grabación.
pub fn escribir(tab: &Tab) -> Vec<u8> {
    let beats = &tab.pulso.beats;
    let eje: Vec<f64> = (0..beats.len()).map(|i| i as f64 * TICKS_POR_BEAT).collect();
    let tick = |segundos: f64| interpolar(segundos, beats, &eje).round() as u32;

    // (tick, orden dentro del tick, bytes)
    let mut eventos: Vec<(u32, u8, Vec<u8>)> = Vec::new();
    for (i, par) in beats.windows(2).enumerate() {
        let microsegundos = ((par[1] - par[0]) * 1e6) as u32;
        let mut tempo = vec![0xFF, 0x51, 0x03];
        tempo.extend_from_slice(&microsegundos.to_be_bytes()[1..]);
        eventos.push((i as u32 * TICKS_POR_BEAT as u32, 0, tempo));
    }
    eventos.push((0, 0, vec![0xC0, 29]));
    for (control, valor) in [(101, 0), (100, 0), (6, RANGO as u8), (38, 0)] {
        eventos.push((0, 0, vec![0xB0, control, valor]));
    }
    for n in &tab.notas {
        let n = &n.oida;
        let (desde, hasta) = (tick(n.ini), tick(n.fin).max(tick(n.ini) + 10));
        let velocidad = 55 + (60.0 * n.fuerza.min(1.0)) as u8;
        eventos.push((desde, 3, vec![0x90, n.midi as u8, velocidad]));
        eventos.push((hasta, 1, vec![0x80, n.midi as u8, 0]));
        if n.bend > 0.0 {
            let (t, semitonos): (Vec<f64>, Vec<f64>) = n.curva.iter().copied().unzip();
            for paso in 0..(n.dur() / 0.012) as usize {
                let s = paso as f64 * 0.012;
                eventos.push((tick(n.ini + s), 2, rueda(interpolar(s, &t, &semitonos))));
            }
            eventos.push((hasta, 2, rueda(0.0)));
        }
    }
    eventos.sort_by_key(|e| (e.0, e.1));

    let mut pista = Vec::new();
    let mut previo = 0;
    for (t, _, bytes) in eventos {
        largo_variable(&mut pista, t - previo);
        pista.extend(bytes);
        previo = t;
    }
    pista.extend([0, 0xFF, 0x2F, 0]);

    let mut archivo = b"MThd\0\0\0\x06\0\0\0\x01".to_vec();
    archivo.extend((TICKS_POR_BEAT as u16).to_be_bytes());
    archivo.extend(b"MTrk");
    archivo.extend((pista.len() as u32).to_be_bytes());
    archivo.extend(pista);
    archivo
}

fn rueda(semitonos: f64) -> Vec<u8> {
    let v = (8192.0 + semitonos / RANGO * 8191.0).round().clamp(0.0, 16383.0) as u16;
    vec![0xE0, (v & 0x7F) as u8, (v >> 7) as u8]
}

fn largo_variable(salida: &mut Vec<u8>, mut v: u32) {
    let mut grupos = vec![(v & 0x7F) as u8];
    while v > 0x7F {
        v >>= 7;
        grupos.push((v & 0x7F) as u8 | 0x80);
    }
    salida.extend(grupos.iter().rev());
}
