use crate::Tab;
use crate::nota::nombre;

const ANCHO: usize = 96;
/// Columnas que ocupa una negra.
const POR_BEAT: usize = 8;

pub fn escribir(tab: &Tab, titulo: &str) -> String {
    let cuerdas = tab.afinacion.cuerdas.len();
    let compases: Vec<Vec<String>> = tab
        .compases()
        .into_iter()
        .map(|compas| {
            let mut filas = vec!["-".to_string(); cuerdas];
            for beat in compas {
                for evento in &beat.eventos {
                    let mut celdas = vec![String::new(); cuerdas];
                    if !evento.sigue {
                        for &i in &evento.notas {
                            celdas[tab.notas[i].cuerda] = signo(tab, i);
                        }
                    }
                    let mas_ancha = celdas.iter().map(|c| c.chars().count()).max().unwrap_or(0);
                    let ancho = (mas_ancha + 1).max((POR_BEAT * evento.largo).div_ceil(beat.division));
                    for (fila, celda) in filas.iter_mut().zip(&celdas) {
                        *fila += &format!("{celda:-<ancho$}");
                    }
                }
            }
            filas
        })
        .collect();

    let mut texto = format!("{titulo}\n{}, {:.0} bpm\n", tab.afinacion.nombre, tab.pulso.bpm);
    let mut desde = 0;
    while desde < compases.len() {
        let mut hasta = desde + 1;
        let mut ancho = compases[desde][0].len();
        while hasta < compases.len() && ancho + compases[hasta][0].len() < ANCHO {
            ancho += compases[hasta][0].len() + 1;
            hasta += 1;
        }
        texto += &format!("\n   {}\n", desde + 1);
        for s in (0..cuerdas).rev() {
            let linea: Vec<&str> = compases[desde..hasta].iter().map(|c| c[s].as_str()).collect();
            texto += &format!("{:2}|{}|\n", nombre(tab.afinacion.cuerdas[s]), linea.join("|"));
        }
        desde = hasta;
    }
    texto + "\nh hammer-on, p pull-off, / y \\ slide, 7b9 bend de un tono, r suelta el bend, ~ vibrato\n"
}

fn signo(tab: &Tab, i: usize) -> String {
    let n = &tab.notas[i];
    let previa = i.checked_sub(1).map(|k| &tab.notas[k]).filter(|p| p.cuerda == n.cuerda);
    let llega = match previa {
        Some(p) if n.oida.ligada => {
            if n.oida.midi > p.oida.midi {
                "h"
            } else {
                "p"
            }
        }
        Some(p) if n.oida.slide => {
            if n.oida.midi > p.oida.midi {
                "/"
            } else {
                "\\"
            }
        }
        _ => "",
    };
    let bend = if n.oida.bend > 0.0 {
        let suelta = if n.oida.suelta_el_bend() { "r" } else { "" };
        format!("b{}{suelta}", n.traste + n.oida.bend.round() as i32)
    } else {
        String::new()
    };
    let vibrato = if n.oida.vibrato { "~" } else { "" };
    format!("{llega}{}{bend}{vibrato}", n.traste)
}
