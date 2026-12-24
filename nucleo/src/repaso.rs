//! Repasa las notas recién oídas y corrige lo que una guitarra no puede hacer.
//!
//! El detector pierde la altura por momentos en las notas largas, y cuando el sonido se apaga lee
//! subarmónicos. Con guitarristas reales, eso partía un bend sostenido en tres o cuatro pedazos y
//! agregaba notas graves que nadie tocó.

use crate::golpes::{ES_PUA, Golpes};
use crate::nota::Nota;

/// Bajo este puntaje es seguro que no hubo púa.
const NO_ES_PUA: f64 = 0.50;
/// Lo más que se dobla una cuerda, con holgura para la medición.
const BEND_MAXIMO: f64 = 4.3;
/// Semitonos desde una nota hasta los subarmónicos que el detector confunde con ella.
const SUBARMONICOS: [f64; 7] = [12.0, 19.0, 24.0, 28.0, 31.0, 34.0, 36.0];

/// `notas`: en orden de inicio.
pub fn repasar(notas: Vec<Nota>, golpes: &Golpes) -> Vec<Nota> {
    let mut quedan: Vec<Nota> = Vec::new();
    for nota in notas {
        let puntaje = golpes.puntaje(nota.ini);
        let Some(previa) = quedan.last() else {
            quedan.push(nota);
            continue;
        };
        if es_fantasma(previa, &nota, puntaje) {
            continue;
        }
        if puntaje < ES_PUA && es_la_misma(previa, &nota) {
            continuar(quedan.last_mut().expect("recién vista"), &nota);
        } else if es_bend_rapido(&quedan, &nota) {
            let paso = quedan.pop().expect("tres peldaños");
            doblar_hasta(quedan.last_mut().expect("tres peldaños"), &paso, &nota);
        } else {
            quedan.push(nota);
        }
    }
    for nota in quedan.iter_mut().filter(|n| n.bend > 0.0) {
        nota.bend = redondear_bend(nota.bend);
    }
    quedan
}

/// Sin púa no se baja de golpe más de lo que alcanza la mano, y menos justo a un subarmónico.
fn es_fantasma(previa: &Nota, nota: &Nota, puntaje: f64) -> bool {
    let salto = nota.suena_al_partir() - previa.suena_al_terminar();
    let entre_dedos = (nota.midi - previa.midi) as f64;
    let subarmonico = SUBARMONICOS.iter().any(|s| (salto + s).abs() < 0.6 || (entre_dedos + s).abs() < 0.6);
    (puntaje < NO_ES_PUA && salto <= -9.0) || (puntaje < ES_PUA && nota.ini - previa.fin < 0.4 && subarmonico)
}

/// Sigue la misma altura, o es el mismo traste con el bend a otra altura.
fn es_la_misma(previa: &Nota, nota: &Nota) -> bool {
    let hoyo = nota.ini - previa.fin;
    let entre_dedos = (nota.midi - previa.midi) as f64;
    let con_bend = previa.bend > 0.0 || nota.bend > 0.0;
    let cabe = nota.midi == previa.midi || (con_bend && entre_dedos >= -0.7 && entre_dedos + nota.bend <= BEND_MAXIMO);
    let sigue = (nota.suena_al_partir() - previa.suena_al_terminar()).abs() <= 0.7;
    (sigue && cabe && hoyo < 0.6) || (nota.midi == previa.midi && con_bend && hoyo < 0.3)
}

fn continuar(previa: &mut Nota, nota: &Nota) {
    if previa.bend > 0.0 || nota.bend > 0.0 {
        let desde = nota.ini - previa.ini;
        let nivel = (nota.midi - previa.midi) as f64;
        if previa.bend == 0.0 {
            previa.curva = vec![(0.0, 0.0), (previa.dur(), 0.0)];
        }
        if nota.bend > 0.0 {
            previa.curva.extend(nota.curva.iter().map(|(t, s)| (desde + t, s + nivel)));
        } else {
            previa.curva.extend([(desde, nivel), (desde + nota.dur(), nivel)]);
        }
        previa.bend = previa.bend.max(nota.bend + nivel);
    }
    previa.fin = nota.fin;
    previa.vibrato |= nota.vibrato;
}

/// Tres alturas seguidas hacia arriba con la del medio de un suspiro: es un bend que subió muy rápido.
fn es_bend_rapido(quedan: &[Nota], nota: &Nota) -> bool {
    let [.., base, paso] = quedan else { return false };
    let pegadas = paso.ini - base.fin < 0.03 && nota.ini - paso.fin < 0.03;
    pegadas
        && base.bend == 0.0
        && nota.bend == 0.0
        && base.dur() < 0.12
        && paso.dur() < 0.09
        && base.midi < paso.midi
        && (1..=2).contains(&(nota.midi - paso.midi))
        && nota.midi - base.midi <= 3
}

fn doblar_hasta(base: &mut Nota, paso: &Nota, arriba: &Nota) {
    base.bend = (arriba.midi - base.midi) as f64;
    base.curva =
        vec![(0.0, 0.0), (base.dur(), 0.4), (paso.fin - base.ini, base.bend), (arriba.fin - base.ini, base.bend)];
    base.fin = arriba.fin;
    base.vibrato = arriba.vibrato;
}

/// Casi todos los bends son de medio tono o de uno, y suelen quedar un poco cortos: solo lo que está
/// claramente entre medio se escribe como cuarto de tono.
fn redondear_bend(semitonos: f64) -> f64 {
    let entero = semitonos.round();
    if entero > 0.0 && (semitonos - entero).abs() <= 0.4 { entero } else { (semitonos * 2.0).round() / 2.0 }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn doblada(ini: f64, fin: f64, midi: i32, bend: f64) -> Nota {
        Nota { bend, curva: vec![(0.0, 0.0), (0.1, bend), (fin - ini, bend)], ..Nota::nueva(ini, fin, midi) }
    }

    #[test]
    fn un_bend_sostenido_es_una_sola_nota() {
        // 72 doblada un tono; el detector la pierde y la retoma como si fuera un 74
        let notas = vec![doblada(0.0, 0.7, 72, 2.0), Nota::nueva(0.75, 1.4, 74)];
        let r = repasar(notas, &Golpes::solo_en(&[0.0]));
        assert_eq!(r.len(), 1);
        assert_eq!((r[0].midi, r[0].bend, r[0].fin), (72, 2.0, 1.4));
        assert_eq!(r[0].curva.last(), Some(&(1.4, 2.0)));
    }

    #[test]
    fn repetir_con_pua_son_dos_notas() {
        let notas = vec![Nota::nueva(0.0, 0.5, 74), Nota::nueva(0.5, 1.0, 74)];
        assert_eq!(repasar(notas.clone(), &Golpes::solo_en(&[0.0, 0.5])).len(), 2);
        assert_eq!(repasar(notas, &Golpes::solo_en(&[0.0])).len(), 1);
    }

    #[test]
    fn la_cola_no_deja_notas_graves() {
        let cola = Nota::nueva(1.1, 1.5, 50); // tres veces más grave que 69
        assert_eq!(repasar(vec![Nota::nueva(0.0, 1.0, 69), cola.clone()], &Golpes::solo_en(&[0.0])).len(), 1);
        // pero una grave con su púa se queda
        assert_eq!(repasar(vec![Nota::nueva(0.0, 1.0, 69), cola], &Golpes::solo_en(&[0.0, 1.1])).len(), 2);
    }

    #[test]
    fn un_bend_muy_rapido_no_son_tres_ligados() {
        let notas = vec![Nota::nueva(0.0, 0.08, 72), Nota::nueva(0.08, 0.13, 73), Nota::nueva(0.13, 1.0, 74)];
        let r = repasar(notas, &Golpes::solo_en(&[0.0, 0.13]));
        assert_eq!((r.len(), r[0].midi, r[0].bend), (1, 72, 2.0));
    }

    #[test]
    fn los_bends_se_escriben_como_los_escribe_una_persona() {
        for (oido, escrito) in [(1.66, 2.0), (1.27, 1.0), (0.88, 1.0), (1.5, 1.5), (2.2, 2.0), (0.5, 0.5)] {
            assert_eq!(redondear_bend(oido), escrito, "{oido}");
        }
    }
}
