//! Todo se prueba por la interfaz pública, igual que lo usa la app.

use nucleo::{
    Acorde, Afinacion, Analisis, Armonia, Cambio, Cancion, Clase, Confianza, Dibujo, Escala, Estudio, Formato, Golpe,
    Instrumento, Material, Modo, Motivo, Nota, Oido, Oyente, Papel, Pedido, Pistas, Posicion, Pulso, Resumen, SR, Tab,
    Tramo, afinacion_por_clave, corregir, exportar, inventar, papeles, posiciones, sonar,
};

const ESTANDAR: [i32; 6] = [40, 45, 50, 55, 59, 64];

/// Una cuerda pulsada: armónicos que decaen siguiendo una curva de altura, con un golpe al partir.
fn cuerda(segundos: f64, altura: impl Fn(f64) -> f64) -> Vec<f32> {
    let mut fase = 0.0;
    let mut azar = 1u32;
    (0..(segundos * SR as f64) as usize)
        .map(|i| {
            let t = i as f64 / SR as f64;
            fase += std::f64::consts::TAU * 440.0 * 2f64.powf((altura(t) - 69.0) / 12.0) / SR as f64;
            azar = azar.wrapping_mul(1664525).wrapping_add(1013904223);
            let golpe = if i < 300 { (azar as f64 / u32::MAX as f64 - 0.5) * (1.0 - i as f64 / 300.0) } else { 0.0 };
            let tono: f64 =
                (1..9).map(|k| (k as f64 * fase).sin() / k as f64 * (-t * (1.0 + 0.6 * k as f64)).exp()).sum();
            (0.3 * (tono + golpe)) as f32
        })
        .collect()
}

fn escuchar(partes: Vec<Vec<f32>>) -> Cancion {
    let silencio = vec![0.0; SR as usize / 4];
    a_solas(Instrumento::Guitarra, [silencio.clone(), partes.concat(), silencio].concat())
}

/// Una canción donde suena un solo instrumento.
fn a_solas(instrumento: Instrumento, audio: Vec<f32>) -> Cancion {
    let mut pistas = en_silencio(audio.len());
    *match instrumento {
        Instrumento::Guitarra => &mut pistas.guitarra,
        Instrumento::Vientos => &mut pistas.otras,
        Instrumento::Piano => &mut pistas.piano,
        Instrumento::Voz => &mut pistas.voz,
    } = audio.clone();
    Cancion::nueva(instrumento, audio, nucleo::escuchar(&pistas).expect("suena algo"))
}

fn en_silencio(largo: usize) -> Pistas {
    let mudo = || vec![0.0; largo];
    Pistas { guitarra: mudo(), bajo: mudo(), bateria: mudo(), voz: mudo(), piano: mudo(), otras: mudo() }
}

fn entera(cancion: &Cancion) -> Analisis {
    cancion.transcribir(Tramo { desde: 0.0, hasta: cancion.dur() }, None)
}

fn alturas(analisis: &Analisis) -> Vec<i32> {
    analisis.notas.iter().map(|n| n.midi).collect()
}

fn a_mano(notas: Vec<Nota>, compas: usize) -> Analisis {
    let beats: Vec<f64> = (0..15).map(|i| i as f64 * 0.5).collect();
    Analisis {
        oido: nucleo::OIDO,
        tramo: Tramo { desde: 0.0, hasta: 7.0 },
        instrumento: Instrumento::Guitarra,
        notas,
        octavas: 0,
        cuerdas: Vec::new(),
        afinacion: Afinacion {
            clave: "estandar".into(),
            nombre: "Estándar".into(),
            cuerdas: ESTANDAR.to_vec(),
            confianza: Confianza::Alta,
            motivo: String::new(),
        },
        pulso: Pulso { unos: (0..beats.len()).step_by(compas).collect(), beats, bpm: 120.0 },
        cents: 0.0,
    }
}

/// Am, F, C y G, dos compases cada uno, a 120.
fn canciones_de_fogata(beats_por_compas: usize) -> (Armonia, Pulso) {
    let beats: Vec<f64> = (0..=8 * beats_por_compas).map(|i| i as f64 * 0.5).collect();
    let largo = beats_por_compas as f64;
    let acordes = [(9, Clase::Menor), (5, Clase::Mayor), (0, Clase::Mayor), (7, Clase::Mayor)];
    let acordes = acordes.iter().enumerate().map(|(i, &(raiz, clase))| {
        let desde = i as f64 * largo;
        Acorde { desde, hasta: desde + largo, raiz, clase }
    });
    let armonia = Armonia { acordes: acordes.collect(), escala: Escala { tonica: 9, modo: Modo::Menor } };
    (armonia, Pulso { unos: (0..beats.len()).step_by(beats_por_compas).collect(), beats, bpm: 120.0 })
}

fn pedir(armonia: &Armonia, pulso: &Pulso, clave: &str, posicion: usize, semilla: u64) -> (Analisis, Posicion) {
    let afinacion = afinacion_por_clave(clave).unwrap();
    let posicion = posiciones(&armonia.escala, &afinacion.cuerdas)[posicion];
    let tramo = Tramo { desde: 0.0, hasta: pulso.beats[4 * pulso.unos[1]] };
    let pedido = Pedido { armonia, motivos: &[], pulso, afinacion: &afinacion, cents: 0.0, tramo, posicion, semilla };
    (inventar(&pedido), posicion)
}

fn caja_de_la_menor() -> Analisis {
    let alturas = [57, 60, 62, 64, 67, 69, 72];
    a_mano(
        alturas.iter().enumerate().map(|(i, m)| Nota::nueva(i as f64 * 0.25, i as f64 * 0.25 + 0.24, *m)).collect(),
        4,
    )
}

#[test]
fn oye_notas_sueltas() {
    let escala = [64, 67, 69, 72, 69, 67, 64, 67];
    let analisis = entera(&escuchar(escala.iter().map(|m| cuerda(0.33, |_| *m as f64)).collect()));
    assert_eq!(alturas(&analisis), escala);
    assert!(analisis.cents.abs() < 5.0);
}

#[test]
fn un_bend_de_un_tono_es_una_sola_nota() {
    let sube = |t: f64| 69.0 + 2.0 * ((t - 0.1) / 0.15).clamp(0.0, 1.0);
    let analisis = entera(&escuchar(vec![cuerda(1.0, |_| 64.0), cuerda(1.0, sube)]));
    assert_eq!(alturas(&analisis), [64, 69]);
    assert_eq!(analisis.notas[1].bend, 2.0);
}

#[test]
fn mide_una_grabacion_corrida() {
    let escala = [64, 67, 69, 72, 74, 72, 69, 67];
    let analisis = entera(&escuchar(escala.iter().map(|m| cuerda(0.33, |_| *m as f64 - 0.35)).collect()));
    assert!((analisis.cents + 35.0).abs() < 6.0, "midió {}", analisis.cents);
    assert_eq!(alturas(&analisis), escala);
}

#[test]
fn un_ejercicio_se_exporta_y_con_ocho_cuerdas_dice_en_que_formato() {
    let estudio = Estudio { tonica: 9, material: Material::Escala(Modo::Menor), dibujo: Dibujo::Tres, semilla: 0 };
    let en = |clave: &str| {
        let afinacion = afinacion_por_clave(clave).unwrap();
        let leccion = estudio.leccion(&afinacion, posiciones(&estudio.escala(), &afinacion.cuerdas)[2]);
        corregir(&leccion.analisis, &[])
    };
    assert!(exportar(&en("7-cuerdas"), "La menor", Formato::Gp5).is_ok());
    let error = exportar(&en("8-cuerdas"), "La menor", Formato::Gp5).unwrap_err().to_string();
    assert!(error.contains("7 cuerdas"));
    let texto = String::from_utf8(exportar(&en("8-cuerdas"), "La menor", Formato::Texto).unwrap()).unwrap();
    assert!(texto.contains("F#|"));
}

/// Un barítono afinado una octava abajo: con la estándar, sus notas graves no podían ser de la guitarra.
#[test]
fn con_una_afinacion_mas_grave_se_oyen_las_notas_que_faltaban() {
    let toca = [40, 33, 35, 38, 45, 33, 36, 40, 31, 43];
    let cancion = escuchar(toca.iter().map(|midi| cuerda(0.4, |_| *midi as f64)).collect());
    let tramo = Tramo { desde: 0.0, hasta: cancion.dur() };
    let oye = |clave: &str| alturas(&cancion.transcribir(tramo, afinacion_por_clave(clave).as_ref()));
    assert_eq!(oye("estandar"), [40, 45, 40, 43]);
    assert_eq!(oye("a-mano:28,33,40,45,50,54"), toca);
}

#[test]
fn una_nota_puesta_a_mano_se_puede_corregir_igual_que_las_oidas() {
    let analisis = caja_de_la_menor();
    let oidas = analisis.notas.len();
    let (a, b) = (analisis.notas[1].ini, analisis.notas[2].ini);
    let ini = (a + b) / 2.0;
    let poner = Cambio::Poner { ini, fin: b, cuerda: 2, traste: 9 };
    let mut cambios = vec![poner.clone()];
    let puesta = |cambios: &[Cambio]| {
        let tab = corregir(&analisis, cambios);
        assert!(tab.notas.windows(2).all(|p| p[0].oida.ini <= p[1].oida.ini), "siguen en orden");
        tab.notas.into_iter().find(|n| n.id == oidas).expect("su id es el que sigue")
    };
    let nota = puesta(&cambios);
    assert_eq!((nota.cuerda, nota.traste, nota.oida.midi), (2, 9, 59));
    // otro traste, en otra cuerda y más tarde
    cambios.push(Cambio::Pisar { nota: oidas, cuerda: 3, traste: 7 });
    cambios.push(Cambio::Correr { nota: oidas, ini: ini + 0.05, fin: b });
    let nota = puesta(&cambios);
    assert_eq!((nota.cuerda, nota.traste, nota.oida.midi, nota.oida.ini), (3, 7, 62, ini + 0.05));
    // la que se pone después recibe el id siguiente aunque la primera se borre
    cambios.extend([Cambio::Borrar { nota: oidas }, poner]);
    let tab = corregir(&analisis, &cambios);
    assert!(tab.notas.iter().any(|n| n.id == oidas + 1) && tab.notas.iter().all(|n| n.id != oidas));
}

#[test]
fn escribir_a_mano_no_mueve_a_las_demas() {
    let analisis = caja_de_la_menor();
    let antes = corregir(&analisis, &[]);
    let (primera, segunda) = (&antes.notas[0], &antes.notas[1]);
    // en la otra punta del mástil, junto con la primera: ninguna mano alcanza, pero es lo que se escribió
    let traste = if primera.traste < 12 { 24 } else { 1 };
    let cuerda = (primera.cuerda + 1) % 6;
    let lejos = Cambio::Poner { ini: primera.oida.ini, fin: primera.oida.fin, cuerda, traste };
    let despues = corregir(&analisis, std::slice::from_ref(&lejos));
    let lugares = |tab: &Tab| tab.notas.iter().map(|n| (n.id, n.cuerda, n.traste)).collect::<Vec<_>>();
    let mut quedaron = lugares(&despues);
    quedaron.retain(|(id, ..)| *id != analisis.notas.len());
    assert_eq!((quedaron, despues.notas.len()), (lugares(&antes), antes.notas.len() + 1));
    // llevada encima de otra, la reemplaza; al deshacer vuelve
    let (ini, fin) = (segunda.oida.ini + 0.01, segunda.oida.fin);
    let encima = [
        lejos,
        Cambio::Pisar { nota: analisis.notas.len(), cuerda: segunda.cuerda, traste: segunda.traste },
        Cambio::Correr { nota: analisis.notas.len(), ini, fin },
    ];
    let esta = |cambios| corregir(&analisis, cambios).notas.iter().any(|n| n.id == segunda.id);
    assert!(!esta(&encima) && esta(&encima[..2]));
}

/// Cualquier serie de correcciones deja una tab que se puede tocar en la pantalla y exportar.
#[test]
fn ninguna_serie_de_correcciones_rompe_la_tab() {
    let mut semilla = 7u64;
    let mut azar = |tope: usize| {
        semilla = semilla.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (semilla >> 33) as usize % tope
    };
    let analisis = caja_de_la_menor();
    for _ in 0..150 {
        let cambios: Vec<Cambio> = (0..azar(30))
            .map(|_| {
                let (nota, cuerda, traste) = (azar(20), azar(7), azar(27) as i32);
                let ini = azar(400) as f64 / 100.0;
                let fin = ini + azar(80) as f64 / 100.0;
                match azar(12) {
                    0..4 => Cambio::Poner { ini, fin, cuerda, traste },
                    4..6 => Cambio::Mover { nota, cuerda },
                    6..8 => Cambio::Pisar { nota, cuerda, traste },
                    8..10 => Cambio::Correr { nota, ini, fin },
                    10 => Cambio::Borrar { nota },
                    _ => Cambio::Afinar { clave: ["eb", "estandar", "drop_d"][azar(3)].into() },
                }
            })
            .collect();
        let tab = corregir(&analisis, &cambios);
        for n in &tab.notas {
            assert_eq!(n.oida.midi, tab.afinacion.cuerdas[n.cuerda] + n.traste, "{cambios:?}");
            assert!((0..=24).contains(&n.traste) && n.oida.fin > n.oida.ini, "{n:?} {cambios:?}");
        }
        for formato in [Formato::Gp5, Formato::Midi, Formato::Texto] {
            exportar(&tab, "Prueba", formato).unwrap();
        }
        sonar(&tab.notas.iter().map(|n| n.oida.clone()).collect::<Vec<_>>(), 0.0, 0.5);
    }
}

#[test]
fn escribir_otro_traste_le_saca_el_bend() {
    let mut analisis = caja_de_la_menor();
    analisis.notas[1].bend = 2.0;
    analisis.notas[1].curva = vec![(0.0, 0.0), (0.2, 2.0)];
    let tab = corregir(&analisis, &[Cambio::Pisar { nota: 1, cuerda: 4, traste: 10 }]);
    let nota = &tab.notas[1];
    assert_eq!((nota.traste, nota.oida.midi, nota.oida.bend, nota.oida.curva.len()), (10, 69, 0.0, 0));
}

#[test]
fn un_acorde_suena_completo() {
    let acorde = [Nota::nueva(0.0, 0.8, 57), Nota::nueva(0.0, 0.8, 64)];
    let fuerza = |x: &[f32]| x.iter().map(|v| (v * v) as f64).sum::<f64>();
    let (juntas, sola) = (sonar(&acorde, 0.0, 1.0), sonar(&acorde[1..], 0.0, 1.0));
    let desde = SR as usize / 4;
    assert!(fuerza(&juntas[desde..]) > 1.4 * fuerza(&sola[desde..]), "la primera no se corta con la segunda");
}

#[test]
fn si_nadie_lleva_una_melodia_lo_dice() {
    assert!(nucleo::escuchar(&en_silencio(5 * SR as usize)).is_err());
}

/// Un viento: el sonido no decae, y de una nota a otra se pasa sin volver a atacar.
fn soplido(alturas: &[i32], cada: f64) -> Vec<f32> {
    let mut fase = 0.0;
    let mut altura = alturas[0] as f64;
    (0..(alturas.len() as f64 * cada * SR as f64) as usize)
        .map(|i| {
            let t = i as f64 / SR as f64;
            let nota = alturas[((t / cada) as usize).min(alturas.len() - 1)] as f64;
            altura += (nota - altura) * 0.003;
            fase += std::f64::consts::TAU * 440.0 * 2f64.powf((altura - 69.0) / 12.0) / SR as f64;
            let aire = (t * 20.0).min(1.0);
            (0.15 * aire * (1..7).map(|k| (k as f64 * fase).sin() / k as f64).sum::<f64>()) as f32
        })
        .collect()
}

#[test]
fn un_saxo_que_liga_todo_se_oye_nota_por_nota() {
    let frase = [62, 65, 69, 72, 71, 69, 65, 62, 64, 67, 70, 74, 72, 70, 67, 64];
    let cancion = a_solas(Instrumento::Vientos, soplido(&frase.repeat(4), 0.22));
    let analisis = entera(&cancion);
    assert_eq!(alturas(&analisis)[..16], frase);
    assert_eq!((analisis.notas.len(), analisis.octavas), (64, 0));
    let partes = &cancion.resumen().partes;
    assert_eq!(partes.iter().map(|p| p.instrumento).collect::<Vec<_>>(), [Instrumento::Vientos]);
    assert_eq!(partes[0].posibles_solos.len(), 1);
    assert_eq!(cancion.resumen().afinacion.clave, "estandar");
}

#[test]
fn si_cabe_mejor_en_el_mastil_lo_baja_una_octava() {
    let agudo = [86, 88, 91, 88, 86, 84, 86, 88];
    let analisis = entera(&a_solas(Instrumento::Vientos, soplido(&agudo.repeat(3), 0.3)));
    assert_eq!(analisis.octavas, -1);
    assert_eq!(alturas(&analisis)[..8], agudo.map(|m| m - 12));
}

#[test]
fn un_resumen_de_las_primeras_versiones_se_sigue_leyendo() {
    let nuevo = escuchar((0..40).map(|i| cuerda(0.3, move |_| [64.0, 67.0, 69.0, 72.0][i % 4])).collect());
    let mut viejo = serde_json::to_value(nuevo.resumen()).unwrap();
    let parte = viejo.as_object_mut().unwrap().remove("partes").unwrap()[0].clone();
    viejo["posibles_solos"] = parte["posibles_solos"].clone();
    viejo["contorno"] = parte["contorno"].clone();
    assert_eq!(&serde_json::from_value::<Resumen>(viejo).unwrap(), nuevo.resumen());
}

#[test]
fn la_digitacion_se_queda_en_la_caja() {
    let tab = corregir(&caja_de_la_menor(), &[]);
    let trastes = || tab.notas.iter().map(|n| n.traste);
    assert!(trastes().max().unwrap() - trastes().min().unwrap() <= 4);
    assert!(tab.notas.iter().all(|n| ESTANDAR[n.cuerda] + n.traste == n.oida.midi));
}

#[test]
fn mover_una_nota_arrastra_a_las_vecinas() {
    let analisis = caja_de_la_menor();
    let (antes, original) = (corregir(&analisis, &[]), analisis.clone());
    let destino = antes.notas[3].cuerda - 1;
    let despues = corregir(&analisis, &[Cambio::Mover { nota: 3, cuerda: destino }]);
    assert_eq!(despues.notas[3].cuerda, destino);
    let vecina = |t: &nucleo::Tab| (t.notas[2].traste - t.notas[3].traste).abs();
    assert!(vecina(&despues) <= 4, "la mano no debería saltar {} trastes", vecina(&despues));
    assert_eq!(analisis, original, "el análisis no se toca");
    assert_eq!(corregir(&analisis, &[]).notas, antes.notas, "sin cambios se vuelve al principio");
}

#[test]
fn borrar_conserva_los_identificadores() {
    let tab = corregir(&caja_de_la_menor(), &[Cambio::Borrar { nota: 2 }]);
    assert_eq!(tab.notas.iter().map(|n| n.id).collect::<Vec<_>>(), [0, 1, 3, 4, 5, 6]);
}

#[test]
fn afinar_recalcula_los_trastes() {
    let tab = corregir(&caja_de_la_menor(), &[Cambio::Afinar { clave: "eb".into() }]);
    assert!(tab.notas.iter().all(|n| ESTANDAR[n.cuerda] - 1 + n.traste == n.oida.midi));
}

#[test]
fn un_cambio_imposible_no_rompe_nada() {
    let cambios = [
        Cambio::Mover { nota: 99, cuerda: 0 },
        Cambio::Mover { nota: 0, cuerda: 40 },
        Cambio::Borrar { nota: 99 },
        Cambio::Pisar { nota: 0, cuerda: 0, traste: 90 },
        Cambio::Correr { nota: 0, ini: 3.0, fin: 2.0 },
        Cambio::Poner { ini: 0.0, fin: 1.0, cuerda: 9, traste: 5 },
        Cambio::Poner { ini: 1.0, fin: 1.0, cuerda: 1, traste: 5 },
        Cambio::Afinar { clave: "no existe".into() },
    ];
    assert_eq!(corregir(&caja_de_la_menor(), &cambios).notas.len(), 7);
}

#[test]
fn el_guitar_pro_se_puede_volver_a_leer() {
    let mut doblada = Nota::nueva(1.5, 2.9, 62);
    doblada.bend = 2.0;
    doblada.curva = vec![(0.0, 0.0), (0.3, 2.0), (1.3, 2.0)];
    let notas = vec![
        Nota::nueva(0.0, 0.25, 64),
        Nota::nueva(0.25, 0.5, 67),
        Nota::nueva(0.5, 0.66, 69),
        Nota::nueva(0.667, 0.83, 67),
        Nota::nueva(0.833, 1.0, 64),
        doblada,
        Nota::nueva(4.0, 4.1, 60),
    ];
    let tab = corregir(&a_mano(notas, 7), &[]);
    let bytes = exportar(&tab, "Prueba en 7", Formato::Gp5).unwrap();
    let mut leida = guitarpro::model::legacy::song::Song::default();
    leida.read_gp5(&bytes).unwrap();
    assert_eq!(leida.name, "Prueba en 7");
    assert_eq!(leida.measure_headers[0].time_signature.numerator, 7);
    let escritas: usize = leida.tracks[0].measures.iter().flat_map(|m| &m.voices[0].beats).map(|b| b.notes.len()).sum();
    assert!(escritas >= 7);
}

#[test]
fn exporta_texto_y_midi() {
    let tab = corregir(&caja_de_la_menor(), &[]);
    let texto = String::from_utf8(exportar(&tab, "Caja", Formato::Texto).unwrap()).unwrap();
    assert!(texto.starts_with("Caja\nEstándar, 120 bpm\n"));
    let midi = exportar(&tab, "Caja", Formato::Midi).unwrap();
    assert!(midi.starts_with(b"MThd") && midi.ends_with(&[0xFF, 0x2F, 0]));
}

/// Un solo distorsionado del que se conoce la respuesta. Avisa si un cambio empeora el oído.
#[test]
fn acierta_en_el_solo_de_referencia() {
    let crudo = include_bytes!("datos/solo.i16");
    let guitarra: Vec<f32> = crudo.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0).collect();
    let verdad: Vec<(f64, i32)> = serde_json::from_str(include_str!("datos/solo.json")).unwrap();
    let oidas = entera(&a_solas(Instrumento::Guitarra, guitarra)).notas;
    let calza = |t: f64, midi: i32| oidas.iter().any(|n| n.midi == midi && (n.ini - t).abs() < 0.05);
    let aciertos = verdad.iter().filter(|(t, m)| calza(*t, *m)).count() as f64;
    assert!(aciertos / verdad.len() as f64 > 0.94, "oyó {aciertos} de {}", verdad.len());
    assert!(aciertos / oidas.len() as f64 > 0.92, "{aciertos} buenas de {} escritas", oidas.len());
}

#[test]
fn sugiere_el_solo_y_no_la_base() {
    let base = (0..40).map(|i| cuerda(0.3, move |_| [40.0, 40.0, 43.0, 45.0][i % 4]));
    let melodia = (0..40).map(|i| cuerda(0.3, move |_| [64.0, 67.0, 69.0, 72.0][i % 4]));
    let cancion = escuchar(base.chain(melodia).collect());
    let [solo] = cancion.resumen().partes[0].posibles_solos[..] else {
        panic!("sugirió {:?}", cancion.resumen().partes)
    };
    assert!((solo.desde - 12.0).abs() < 3.0 && solo.hasta > 21.0, "sugirió {solo:?}");
}

#[test]
fn una_frase_se_puede_tocar_en_su_posicion() {
    for (compas, clave) in [(4, "estandar"), (7, "estandar"), (3, "drop-d"), (5, "7-cuerdas"), (4, "eb")] {
        let (armonia, pulso) = canciones_de_fogata(compas);
        for semilla in 0..40 {
            let (frase, caja) = pedir(&armonia, &pulso, clave, semilla as usize % 5, semilla);
            let tab = corregir(&frase, &[]);
            assert!(tab.notas.len() >= 6, "muy pocas notas: {}", tab.notas.len());
            assert_eq!(tab.notas.len(), frase.notas.len());
            let largo = frase.tramo.hasta - frase.tramo.desde;
            assert!((largo - 2.0 * compas as f64).abs() < 1e-9, "dura {largo}");
            assert!(tab.notas.iter().all(|n| (caja.desde..=caja.hasta).contains(&n.traste)));
            assert!(tab.notas.windows(2).all(|p| p[1].oida.ini >= p[0].oida.fin - 1e-9));
            assert!(tab.notas.iter().all(|n| n.oida.dur() > 0.05 && n.oida.fin <= largo + 1e-9));
        }
    }
}

#[test]
fn una_frase_calza_con_los_acordes_y_descansa_al_final() {
    let (armonia, pulso) = canciones_de_fogata(4);
    let (mut descansan, mut largas_en_el_acorde, mut largas) = (0, 0, 0);
    for semilla in 0..60 {
        let (frase, _) = pedir(&armonia, &pulso, "estandar", 1, semilla);
        let papel = |n: &Nota| {
            let suena = n.midi + n.bend.round() as i32;
            papeles(&armonia.escala, armonia.en(n.ini + 0.03))[suena.rem_euclid(12) as usize]
        };
        assert!(frase.notas.iter().all(|n| papel(n).is_some()), "hay notas de afuera");
        let del_acorde = |n: &Nota| matches!(papel(n), Some(Papel::Raiz | Papel::Acorde));
        descansan += del_acorde(frase.notas.last().unwrap()) as usize;
        largas += frase.notas.iter().filter(|n| n.dur() >= 0.45).count();
        largas_en_el_acorde += frase.notas.iter().filter(|n| n.dur() >= 0.45 && del_acorde(n)).count();
    }
    assert!(descansan >= 57, "solo {descansan} de 60 terminan en el acorde");
    assert!(largas_en_el_acorde * 10 >= largas * 6, "{largas_en_el_acorde} de {largas}");
}

#[test]
fn otra_semilla_da_otra_frase() {
    let (armonia, pulso) = canciones_de_fogata(4);
    let frase = |semilla| pedir(&armonia, &pulso, "estandar", 1, semilla).0;
    assert_eq!(frase(3), frase(3));
    let distintas: std::collections::HashSet<Vec<i32>> = (0..20).map(|s| alturas(&frase(s))).collect();
    assert_eq!(distintas.len(), 20);
}

#[test]
fn la_frase_usa_el_ritmo_de_la_cancion() {
    let (armonia, pulso) = canciones_de_fogata(4);
    let afinacion = afinacion_por_clave("estandar").unwrap();
    let golpe = |en, paso| Golpe { en, dura: 0.5, paso };
    let motivo = Motivo { t: 0.0, beats: 4, golpes: vec![golpe(0.5, 0), golpe(1.5, 2), golpe(2.5, 2), golpe(3.5, -2)] };
    let frase = inventar(&Pedido {
        armonia: &armonia,
        motivos: &[motivo.clone(), motivo.clone(), motivo],
        pulso: &pulso,
        afinacion: &afinacion,
        cents: 0.0,
        tramo: Tramo { desde: 2.0, hasta: 10.0 },
        posicion: posiciones(&armonia.escala, &afinacion.cuerdas)[1],
        semilla: 0,
    });
    // todo a contratiempo, menos la nota donde descansa el final
    let en_beats: Vec<f64> = frase.notas.iter().map(|n| n.ini / 0.5).collect();
    let (ultima, resto) = en_beats.split_last().unwrap();
    assert!(resto.iter().all(|b| (b.fract() - 0.5).abs() < 1e-6), "{en_beats:?}");
    assert!(ultima.fract().abs() < 1e-6, "{ultima}");
}

#[test]
fn la_frase_suena_como_dice_su_tab() {
    let (armonia, pulso) = canciones_de_fogata(4);
    let (frase, _) = pedir(&armonia, &pulso, "estandar", 1, 5);
    let audio = sonar(&frase.notas, 0.0, frase.tramo.hasta);
    let oida = entera(&a_solas(Instrumento::Guitarra, audio));
    let calza = |n: &&Nota| {
        let suena = |n: &Nota| n.midi as f64 + n.bend;
        oida.notas.iter().any(|o| (o.ini - n.ini).abs() < 0.08 && (suena(o) - suena(n)).abs() < 1.1)
    };
    let bien = frase.notas.iter().filter(calza).count();
    assert!(bien * 10 >= frase.notas.len() * 8, "{bien} de {}", frase.notas.len());
}

#[test]
fn oye_los_acordes_y_la_escala() {
    // cada acorde rasgueado cuatro veces, con su bajo
    let vueltas = [[45, 52, 57, 60, 64], [41, 53, 57, 60, 65], [48, 52, 55, 60, 64], [43, 50, 55, 59, 67]];
    let rasgueo = |notas: [i32; 5]| {
        let cuerdas = notas.map(|m| cuerda(0.5, move |_| m as f64));
        (0..cuerdas[0].len()).map(|i| cuerdas.iter().map(|c| c[i]).sum::<f32>() / 4.0).collect::<Vec<f32>>()
    };
    let cancion = escuchar(vueltas.iter().chain(&vueltas).flat_map(|v| (0..4).map(|_| rasgueo(*v))).collect());
    let Armonia { acordes, escala } = &cancion.resumen().armonia;
    let nombres: Vec<String> = acordes.iter().map(|a| a.nombre(escala)).collect();
    assert_eq!(nombres[..4], ["Am", "F", "C", "G"], "{nombres:?}");
    // Do mayor y La menor son las mismas notas
    assert!([(0, Modo::Mayor), (9, Modo::Menor)].contains(&(escala.tonica, escala.modo)), "{escala:?}");
}

/// Toca `audio` de a pedacitos, como llega de una interfaz, y devuelve qué se oyó y en qué segundo.
fn tocar_en_vivo(oyente: &mut Oyente, audio: &[f32]) -> Option<(Oido, f64)> {
    audio.chunks(128).enumerate().find_map(|(i, b)| Some((oyente.oir(b)?, (i + 1) as f64 * 128.0 / SR as f64)))
}

fn a_la_vez(notas: &[i32]) -> Vec<f32> {
    let cuerdas: Vec<Vec<f32>> = notas.iter().map(|m| cuerda(0.6, move |_| *m as f64)).collect();
    (0..cuerdas[0].len()).map(|i| cuerdas.iter().map(|c| c[i]).sum::<f32>() / 3.0).collect()
}

#[test]
fn en_vivo_acepta_la_nota_al_tiro() {
    for midi in [35, 40, 45, 52, 60, 69, 76, 88] {
        let mut oyente = Oyente::nuevo(SR);
        oyente.oir(&vec![0.0; SR as usize / 5]);
        oyente.esperar(&[midi as f64]);
        let (oido, demora) = tocar_en_vivo(&mut oyente, &cuerda(0.6, |_| midi as f64)).expect("algo se oye");
        assert_eq!(oido, Oido::Acierto, "{midi}");
        assert!(demora < 0.1, "{midi} demoró {demora}");
    }
}

#[test]
fn en_vivo_dice_cual_sono_en_vez_de_la_esperada() {
    for (esperada, tocada) in [(60, 62), (60, 59), (64, 52), (52, 64), (45, 47)] {
        let mut oyente = Oyente::nuevo(SR);
        oyente.esperar(&[esperada as f64]);
        let nota = cuerda(0.9, |_| tocada as f64);
        let (oido, cuando) = tocar_en_vivo(&mut oyente, &nota).expect("algo se oye");
        assert_eq!(oido, Oido::Otra(tocada), "esperaba {esperada} y sonó {tocada}");
        // y no lo repite mientras siga vibrando la misma
        assert_eq!(tocar_en_vivo(&mut oyente, &nota[(cuando * SR as f64) as usize..]), None);
    }
}

#[test]
fn en_vivo_una_repetida_necesita_otra_pua() {
    let larga = cuerda(1.2, |_| 57.0);
    let mut oyente = Oyente::nuevo(SR);
    oyente.esperar(&[57.0]);
    let (_, demora) = tocar_en_vivo(&mut oyente, &larga).expect("la primera");
    oyente.esperar(&[57.0]);
    let resto = &larga[(demora * SR as f64) as usize..];
    assert_eq!(tocar_en_vivo(&mut oyente, resto), None, "sigue sonando, pero nadie la volvió a tocar");
    assert_eq!(tocar_en_vivo(&mut oyente, &larga).map(|(o, _)| o), Some(Oido::Acierto));
}

#[test]
fn en_vivo_un_bend_vale_cuando_llega_arriba() {
    let sube = |t: f64| 67.0 + 2.0 * ((t - 0.2) / 0.25).clamp(0.0, 1.0);
    let mut oyente = Oyente::nuevo(SR);
    oyente.esperar(&[69.0]);
    let mut cuando = 0.0;
    let mut oido = None;
    for bloque in cuerda(1.0, sube).chunks(128) {
        cuando += 128.0 / SR as f64;
        // antes de subir puede avisar que todavía suena la otra
        if oyente.oir(bloque) == Some(Oido::Acierto) {
            oido = Some(cuando);
            break;
        }
    }
    let cuando = oido.expect("el bend llega");
    assert!((0.38..0.6).contains(&cuando), "lo aceptó a los {cuando}");
}

#[test]
fn en_vivo_reconoce_un_acorde_y_no_otro() {
    let suena = |esperado: &[i32], tocado: &[i32]| {
        let mut oyente = Oyente::nuevo(SR);
        oyente.oir(&vec![0.0; SR as usize / 5]);
        oyente.esperar(&esperado.iter().map(|m| *m as f64).collect::<Vec<_>>());
        tocar_en_vivo(&mut oyente, &a_la_vez(tocado)).map(|(o, _)| o) == Some(Oido::Acierto)
    };
    for acorde in [vec![45, 52], vec![40, 47, 52], vec![57, 60, 64], vec![62, 66]] {
        assert!(suena(&acorde, &acorde), "{acorde:?}");
        for corrido in [-2, -1, 1, 2] {
            let otro: Vec<i32> = acorde.iter().map(|m| m + corrido).collect();
            assert!(!suena(&acorde, &otro), "pidió {acorde:?} y aceptó {otro:?}");
        }
    }
}
