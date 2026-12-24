use std::path::Path;

use separador::{Avance, separar};

#[test]
fn un_modelo_que_no_existe_da_error_y_no_se_cae() {
    let error = separar(Path::new("/no/existe.gguf"), &[0.0; 2000], &Avance::default()).err().expect("falla");
    assert!(error.to_string().contains("GGUF"), "{error}");
}

#[test]
fn rechaza_audio_impar() {
    assert!(separar(Path::new("x"), &[0.0; 3], &Avance::default()).is_err());
}

/// Lento y necesita el modelo: MODELO=ruta.gguf cargo test -p separador --release -- --ignored
#[test]
#[ignore]
fn las_pistas_suman_la_mezcla() {
    let modelo = std::env::var("MODELO").expect("define MODELO con la ruta del .gguf");
    let audio: Vec<f32> = (0..6 * 44100)
        .flat_map(|i| {
            let t = i as f32 / 44100.0;
            let bajo = 0.3 * (std::f32::consts::TAU * 55.0 * t).sin();
            let golpe = if i % 22050 < 400 { 0.5 * (1.0 - (i % 22050) as f32 / 400.0) } else { 0.0 };
            [bajo + golpe, bajo + golpe]
        })
        .collect();
    let avance = Avance::default();
    let p = separar(Path::new(&modelo), &audio, &avance).unwrap().expect("nadie canceló");
    let error: f32 = (0..audio.len())
        .map(|i| (p.bajo[i] + p.bateria[i] + p.otras[i] + p.voz[i] + p.guitarra[i] + p.piano[i] - audio[i]).powi(2))
        .sum();
    let total: f32 = audio.iter().map(|v| v * v).sum();
    assert!(error < 0.05 * total, "se perdió {:.1}% de la energía", 100.0 * error / total);
    assert_eq!(avance.porcentaje(), 100);
}
