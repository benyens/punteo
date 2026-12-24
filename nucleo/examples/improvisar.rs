//! Inventa frases sobre una canción ya escuchada y las escribe como JSON, junto con los nombres de los acordes
//! y el papel de cada nota. Lo usa el banco de pruebas.
//!
//!     cargo run --release --example improvisar -- resumen.json desde hasta semilla... > frases.json

use nucleo::{Pedido, Resumen, Tramo, inventar, nombres, papeles, posiciones};

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let resumen: Resumen = serde_json::from_slice(&std::fs::read(&args[1])?)?;
    let tramo = Tramo { desde: args[2].parse()?, hasta: args[3].parse()? };
    let cajas = posiciones(&resumen.armonia.escala, &resumen.afinacion.cuerdas);
    let mut frases = Vec::new();
    for semilla in &args[4..] {
        let semilla: u64 = semilla.parse()?;
        frases.push(inventar(&Pedido {
            armonia: &resumen.armonia,
            motivos: &resumen.motivos,
            pulso: &resumen.pulso,
            afinacion: &resumen.afinacion,
            cents: 0.0,
            tramo,
            posicion: cajas[semilla as usize % cajas.len()],
            semilla,
        }));
    }
    let armonia = &resumen.armonia;
    let acordes: Vec<String> = armonia.acordes.iter().map(|a| a.nombre(&armonia.escala)).collect();
    let notas: Vec<_> = armonia.acordes.iter().map(|a| nombres(&armonia.escala, a)).collect();
    let papeles: Vec<_> = armonia.acordes.iter().map(|a| papeles(&armonia.escala, a)).collect();
    println!(
        "{}",
        serde_json::json!({ "frases": frases, "posiciones": cajas, "nombres": acordes, "notas": notas, "papeles": papeles })
    );
    Ok(())
}
