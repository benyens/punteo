//! Inventa una frase para tocar sobre un pedazo de la canción.
//!
//! El ritmo y el dibujo salen de motivos de la propia canción; las notas, de la escala y los acordes, dentro
//! de una posición del mástil. La forma es la de siempre: idea, respuesta, la idea de nuevo, y un final que
//! descansa en el acorde. Los pesos están puestos para que las proporciones (cuántas notas son del acorde,
//! cuánto se salta, cuánto se respira) se parezcan a las de 180 improvisaciones reales de GuitarSet.

use crate::afinacion::Afinacion;
use crate::armonia::{Armonia, Papel, papeles};
use crate::mastil::Posicion;
use crate::motivos::{Golpe, Motivo};
use crate::nota::Nota;
use crate::ritmo::Pulso;
use crate::{Analisis, Instrumento, OIDO, Tramo};

/// Lo que hay que saber para inventar una frase. Todo en segundos de la canción.
pub struct Pedido<'a> {
    pub armonia: &'a Armonia,
    pub motivos: &'a [Motivo],
    pub pulso: &'a Pulso,
    pub afinacion: &'a Afinacion,
    pub cents: f64,
    /// Se extiende hasta completar los compases que toca, con un máximo de ocho.
    pub tramo: Tramo,
    pub posicion: Posicion,
    /// Con la misma semilla sale siempre la misma frase.
    pub semilla: u64,
}

pub fn inventar(pedido: &Pedido) -> Analisis {
    let mut azar = Azar(pedido.semilla.wrapping_mul(0x9E37_79B9).wrapping_add(41));
    let compases = compases_del_tramo(pedido);
    let (primero, _) = compases[0];
    let (ultimo, beats) = compases[compases.len() - 1];
    let tramo =
        Tramo { desde: pedido.pulso.segundo(primero as f64), hasta: pedido.pulso.segundo((ultimo + beats) as f64) };
    let golpes = ritmo(pedido, &compases, &mut azar);
    let lugares = elegir_notas(pedido, &golpes, &mut azar);
    let mut notas: Vec<Nota> = golpes
        .iter()
        .zip(&lugares)
        .map(|(g, l)| Nota::nueva(g.ini - tramo.desde, g.fin - tramo.desde, l.midi))
        .collect();
    adornar(pedido, &golpes, &lugares, &mut notas, &mut azar);
    Analisis {
        oido: OIDO,
        tramo,
        instrumento: Instrumento::Guitarra,
        notas,
        octavas: 0,
        cuerdas: lugares.iter().map(|l| l.cuerda).collect(),
        afinacion: pedido.afinacion.clone(),
        pulso: pedido.pulso.recortar(tramo.desde, tramo.hasta),
        cents: pedido.cents,
    }
}

/// Un ataque de la frase, todavía sin altura.
struct Ataque {
    ini: f64,
    fin: f64,
    /// Semitonos que se movía el motivo original; `None` al empezar uno.
    dibujo: Option<i32>,
    /// Se queda sonando, o cae al partir el compás: ahí se nota si es del acorde.
    pesa: bool,
    en_el_beat: bool,
    /// Después viene un respiro.
    cierra: bool,
    /// De 0 a 1, qué tan avanzada va la frase.
    avance: f64,
}

struct Lugar {
    cuerda: usize,
    traste: i32,
    midi: i32,
}

fn compases_del_tramo(pedido: &Pedido) -> Vec<(usize, usize)> {
    let todos = pedido.pulso.compases();
    let inicio = |c: &(usize, usize)| pedido.pulso.segundo(c.0 as f64);
    let primero = todos.partition_point(|c| inicio(c) <= pedido.tramo.desde + 0.08).saturating_sub(1);
    let hasta = todos.partition_point(|c| inicio(c) < pedido.tramo.hasta - 0.08);
    todos[primero..hasta.clamp(primero + 1, primero + 8)].to_vec()
}

fn ritmo(pedido: &Pedido, compases: &[(usize, usize)], azar: &mut Azar) -> Vec<Ataque> {
    let beats = compases[0].1;
    let idea = motivo(pedido, beats, azar);
    let respuesta = motivo(pedido, beats, azar);
    let total = compases.len();
    let mut ataques: Vec<Ataque> = Vec::new();
    for (i, &(primero, beats_de_este)) in compases.iter().enumerate() {
        let largo = beats_de_este as f64;
        let es_final = i + 1 == total;
        let celda: Vec<Golpe> = match i % 4 {
            _ if es_final => final_de(&idea, largo),
            1 => con_respiro(&respuesta, largo),
            3 => con_respiro(&idea, largo),
            _ => idea.iter().filter(|g| g.en < largo).copied().collect(),
        };
        for (j, golpe) in celda.iter().enumerate() {
            let ini = pedido.pulso.segundo(primero as f64 + golpe.en);
            let fin = pedido.pulso.segundo(primero as f64 + (golpe.en + golpe.dura).min(largo));
            if ataques.last().is_some_and(|a| ini - a.ini < 0.1) {
                continue; // más rápido que esto ya no es una idea para aprender
            }
            if let Some(previo) = ataques.last_mut() {
                previo.fin = previo.fin.min(ini);
            }
            let en_el_beat = golpe.en.fract().abs() < 0.01;
            ataques.push(Ataque {
                ini,
                fin: fin.max(ini + 0.08),
                dibujo: (j > 0).then_some(golpe.paso),
                pesa: golpe.dura >= 0.9 || golpe.en < 0.01,
                en_el_beat,
                cierra: j + 1 == celda.len() && (es_final || i % 2 == 1),
                avance: (i as f64 + golpe.en / largo) / total as f64,
            });
        }
    }
    ataques
}

/// Un compás de la canción para usar de idea; si no hay ninguno que sirva, uno armado de a pedazos.
fn motivo(pedido: &Pedido, beats: usize, azar: &mut Azar) -> Vec<Golpe> {
    let periodo = 60.0 / pedido.pulso.bpm;
    let sirven: Vec<&Motivo> = pedido
        .motivos
        .iter()
        .filter(|m| m.beats == beats && m.golpes.windows(2).all(|p| (p[1].en - p[0].en) * periodo > 0.09))
        .collect();
    if sirven.len() < 3 {
        return armado(beats, azar);
    }
    // los de por ahí cerca se parecen más a lo que está sonando, y con más notas dan más para tocar
    let cerca = |m: &Motivo| 0.15 + 1.0 / (1.0 + (m.t - pedido.tramo.desde).abs() / 20.0);
    let elegido = azar.elegir(&sirven, |m| cerca(m) * m.golpes.len().min(2 * beats) as f64);
    elegido.golpes.clone()
}

fn armado(beats: usize, azar: &mut Azar) -> Vec<Golpe> {
    const PEDAZOS: [(&[f64], f64); 8] = [
        (&[], 0.10),
        (&[0.0], 0.25),
        (&[0.0, 0.5], 0.30),
        (&[0.5], 0.08),
        (&[0.0, 0.75], 0.06),
        (&[0.0, 0.5, 0.75], 0.09),
        (&[0.0, 0.25, 0.5], 0.05),
        (&[0.0, 0.25, 0.5, 0.75], 0.07),
    ];
    let mut golpes: Vec<Golpe> = Vec::new();
    for beat in 0..beats {
        let (pedazo, _) = azar.elegir(&PEDAZOS, |(_, peso)| *peso);
        for en in *pedazo {
            let paso = [-3, -2, -2, 0, 2, 2, 3, 5][azar.hasta(8)];
            golpes.push(Golpe { en: beat as f64 + en, dura: 1.0, paso });
        }
    }
    if golpes.len() < 2 {
        golpes = (0..beats).map(|b| Golpe { en: b as f64, dura: 1.0, paso: 2 }).collect();
    }
    for i in 1..golpes.len() {
        golpes[i - 1].dura = golpes[i].en - golpes[i - 1].en;
    }
    golpes
}

/// El último beat queda libre: una frase sin aire no se entiende.
fn con_respiro(motivo: &[Golpe], beats: f64) -> Vec<Golpe> {
    let tope = (beats - 1.0).max(1.0);
    motivo.iter().filter(|g| g.en < tope).map(|g| Golpe { dura: g.dura.min(tope + 0.5 - g.en), ..*g }).collect()
}

/// Parte como la idea y se queda en una nota larga.
fn final_de(motivo: &[Golpe], beats: f64) -> Vec<Golpe> {
    let llegada = (beats / 2.0).ceil();
    let mut golpes: Vec<Golpe> = motivo.iter().filter(|g| g.en < llegada - 0.2).copied().collect();
    if let Some(ultimo) = golpes.last_mut() {
        ultimo.dura = ultimo.dura.min(llegada - ultimo.en);
    }
    golpes.push(Golpe { en: llegada, dura: (beats - llegada - 0.25).max(0.75), paso: -2 });
    golpes
}

/// El camino por la posición que mejor junta acorde, dibujo del motivo y comodidad, con algo de azar.
fn elegir_notas(pedido: &Pedido, ataques: &[Ataque], azar: &mut Azar) -> Vec<Lugar> {
    let Posicion { desde, hasta } = pedido.posicion;
    let cuerdas = &pedido.afinacion.cuerdas;
    let lugares: Vec<Lugar> = (0..cuerdas.len())
        .flat_map(|cuerda| (desde..=hasta).map(move |traste| (cuerda, traste)))
        .map(|(cuerda, traste)| Lugar { cuerda, traste, midi: cuerdas[cuerda] + traste })
        .collect();
    let agudo = (cuerdas[cuerdas.len() - 1] + hasta) as f64;
    let mut costos: Vec<Vec<f64>> = Vec::new();
    let mut previos: Vec<Vec<usize>> = Vec::new();
    for (i, ataque) in ataques.iter().enumerate() {
        let sobre = papeles(&pedido.armonia.escala, pedido.armonia.en(ataque.ini + 0.03));
        // sube hacia los dos tercios y vuelve
        let altura = agudo - 13.0 + 8.0 * (std::f64::consts::PI * ataque.avance.powf(1.4)).sin();
        let propios: Vec<f64> = lugares
            .iter()
            .map(|l| {
                let Some(papel) = sobre[l.midi.rem_euclid(12) as usize] else { return 1e3 };
                let calza = match (papel, ataque.cierra, ataque.pesa) {
                    (Papel::Raiz, true, _) => 0.0,
                    (Papel::Acorde, true, _) => 0.2,
                    (_, true, _) => 3.0,
                    (Papel::Raiz, _, true) => 0.0,
                    (Papel::Acorde, _, true) => 0.0,
                    (Papel::Pentatonica, _, true) => 0.6,
                    (Papel::DePaso, _, true) => 1.6,
                    (Papel::Raiz, ..) => 0.0,
                    (Papel::Acorde, ..) => 0.2,
                    (Papel::Pentatonica, ..) => 0.05,
                    (Papel::DePaso, ..) => {
                        if ataque.en_el_beat {
                            0.5
                        } else {
                            0.25
                        }
                    }
                };
                calza + 0.05 * (l.midi as f64 - altura).abs() + 0.6 * azar.gumbel()
            })
            .collect();
        let (costo, previo) = match costos.last() {
            None => (propios, vec![0; lugares.len()]),
            Some(antes) => lugares
                .iter()
                .zip(propios)
                .map(|(l, propio)| {
                    let llegar = |a: usize| antes[a] + pasar(&lugares[a], l, ataques, i);
                    let mejor = (0..lugares.len()).min_by(|&a, &b| llegar(a).total_cmp(&llegar(b))).unwrap_or(0);
                    (propio + llegar(mejor), mejor)
                })
                .unzip(),
        };
        costos.push(costo);
        previos.push(previo);
    }
    let ultimo = costos.last().map_or(&[][..], |c| c);
    let mut lugar = (0..ultimo.len()).min_by(|&a, &b| ultimo[a].total_cmp(&ultimo[b])).unwrap_or(0);
    let mut camino: Vec<Lugar> = Vec::with_capacity(ataques.len());
    for previo in previos.iter().rev() {
        let Lugar { cuerda, traste, midi } = lugares[lugar];
        camino.push(Lugar { cuerda, traste, midi });
        lugar = previo[lugar];
    }
    camino.reverse();
    camino
}

fn pasar(a: &Lugar, b: &Lugar, ataques: &[Ataque], i: usize) -> f64 {
    let salto = b.midi - a.midi;
    let mut costo = match salto.abs() {
        0 => 0.35,
        1 => 0.0,
        2 => 0.0,
        3 => 0.5,
        4 => 0.8,
        5 => 0.9,
        7 => 1.4,
        12 => 1.6,
        n => 1.2 + 0.15 * n as f64,
    };
    if let Some(dibujo) = ataques[i].dibujo {
        costo += 0.10 * (salto - dibujo.clamp(-7, 7)).abs() as f64;
        costo += if salto.signum() == dibujo.signum() { 0.0 } else { 0.5 };
    }
    let entre_cuerdas = b.cuerda.abs_diff(a.cuerda);
    let apuro = if ataques[i].ini - ataques[i - 1].ini < 0.16 { 2.0 } else { 1.0 };
    costo + apuro * 0.3 * entre_cuerdas.saturating_sub(1) as f64
}

/// Bends, vibratos y ligados, donde una mano los haría.
fn adornar(pedido: &Pedido, ataques: &[Ataque], lugares: &[Lugar], notas: &mut [Nota], azar: &mut Azar) {
    let mut ultimo_bend = f64::MIN;
    for i in 0..notas.len() {
        let (dur, lugar) = (notas[i].dur(), &lugares[i]);
        notas[i].vibrato = dur > 0.55;
        if i > 0 && lugares[i - 1].cuerda == lugar.cuerda && notas[i - 1].bend == 0.0 {
            let espera = ataques[i].ini - ataques[i - 1].ini;
            let salto = (lugar.traste - lugares[i - 1].traste).abs();
            let al_aire = lugar.traste == 0 || lugares[i - 1].traste == 0;
            if (1..=4).contains(&salto) && espera < 0.3 && !ataques[i].pesa && azar.uno() < 0.45 {
                notas[i].ligada = true;
            } else if salto == 2 && !al_aire && (0.15..0.5).contains(&espera) && azar.uno() < 0.12 {
                notas[i].slide = true;
            }
        }
        // llegar a una nota del acorde doblando la cuerda desde un tono más abajo
        let sobre = papeles(&pedido.armonia.escala, pedido.armonia.en(ataques[i].ini + 0.03));
        let base = lugar.midi - 2;
        let se_puede = lugar.cuerda + 3 >= pedido.afinacion.cuerdas.len()
            && lugar.traste - 2 >= pedido.posicion.desde.max(3)
            && sobre[base.rem_euclid(12) as usize].is_some()
            && !notas[i].ligada
            && !notas[i].slide;
        if se_puede && dur > 0.32 && ataques[i].ini - ultimo_bend > 2.5 && azar.uno() < 0.5 {
            let sube = (0.4 * dur).min(0.22);
            notas[i].midi = base;
            notas[i].bend = 2.0;
            notas[i].curva = vec![(0.0, 0.0), (0.3 * sube, 0.1), (sube, 2.0), (dur, 2.0)];
            ultimo_bend = ataques[i].ini;
        }
    }
}

/// SplitMix64: chico, parejo y siempre igual con la misma semilla.
struct Azar(u64);

impl Azar {
    fn uno(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }

    fn hasta(&mut self, n: usize) -> usize {
        ((self.uno() * n as f64) as usize).min(n - 1)
    }

    /// Sumado a cada costo, elegir el menor equivale a sortear según qué tan bueno es cada uno.
    fn gumbel(&mut self) -> f64 {
        (-(self.uno().max(1e-12)).ln()).ln()
    }

    fn elegir<'a, T>(&mut self, de: &'a [T], peso: impl Fn(&T) -> f64) -> &'a T {
        let mut queda = self.uno() * de.iter().map(&peso).sum::<f64>();
        de.iter()
            .find(|x| {
                queda -= peso(x);
                queda <= 0.0
            })
            .unwrap_or(&de[de.len() - 1])
    }
}
