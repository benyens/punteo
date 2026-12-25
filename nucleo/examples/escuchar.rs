//! Corre el núcleo sobre pistas crudas (f32 mono, 44100 Hz) y escribe el resultado como JSON.
//! Lo usa el banco de pruebas para comparar con soluciones conocidas.
//!
//!     cargo run --release --example escuchar -- carpeta desde hasta [carpeta_de_salida]

use nucleo::{Cancion, Formato, Instrumento, Pistas, Tramo, corregir, escuchar, exportar};

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let pista = |nombre: &str| -> Vec<f32> {
        std::fs::read(format!("{}/{nombre}.f32", args[1]))
            .map(|b| b.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect())
            .unwrap_or_default()
    };
    let guitarra = pista("guitarra");
    let o_silencio = |mut x: Vec<f32>| {
        x.resize(guitarra.len(), 0.0);
        x
    };
    let pistas = Pistas {
        bajo: o_silencio(pista("bajo")),
        bateria: o_silencio(pista("bateria")),
        voz: o_silencio(pista("voz")),
        piano: o_silencio(pista("piano")),
        otras: o_silencio(pista("otras")),
        guitarra: guitarra.clone(),
    };
    let reloj = std::time::Instant::now();
    let resumen = escuchar(&pistas)?;
    let cancion = Cancion::nueva(Instrumento::Guitarra, pistas.guitarra, resumen);
    let escuchar = reloj.elapsed().as_secs_f64();
    let analisis = cancion.transcribir(Tramo { desde: args[2].parse()?, hasta: args[3].parse()? }, None);
    let transcribir = reloj.elapsed().as_secs_f64() - escuchar;
    let tab = corregir(&analisis, &[]);
    if let Some(salida) = args.get(4) {
        for (formato, nombre) in [(Formato::Gp5, "solo.gp5"), (Formato::Midi, "solo.mid"), (Formato::Texto, "solo.txt")]
        {
            std::fs::write(format!("{salida}/{nombre}"), exportar(&tab, "Prueba", formato)?)?;
        }
    }
    println!(
        "{}",
        serde_json::json!({
            "analisis": analisis, "tab": tab.notas, "resumen": cancion.resumen(),
            "segundos": { "escuchar": escuchar, "transcribir": transcribir },
        })
    );
    Ok(())
}
