//! Procesamiento de señal. Reproduce el comportamiento de scipy y numpy que usaba la versión de
//! referencia, para que las notas salgan iguales.

use realfft::RealFftPlanner;

/// Cambia la frecuencia de muestreo con un filtro polifásico (ventana de Kaiser, beta 5).
pub fn remuestrear(x: &[f32], de: u32, a: u32) -> Vec<f32> {
    let g = mcd(de, a);
    remuestrear_razon(x, a / g, de / g)
}

/// Igual que [`remuestrear`], con la razón `sube / baja` explícita.
pub fn remuestrear_razon(x: &[f32], sube: u32, baja: u32) -> Vec<f32> {
    if sube == baja {
        return x.to_vec();
    }
    let (sube, baja) = (sube as i64, baja as i64);
    let mayor = sube.max(baja);
    let medio = 10 * mayor;
    let corte = 1.0 / mayor as f64;
    let mut filtro: Vec<f64> = (-medio..=medio)
        .map(|n| {
            let t = n as f64 * corte;
            let sinc = if n == 0 { 1.0 } else { (std::f64::consts::PI * t).sin() / (std::f64::consts::PI * t) };
            let borde = 1.0 - (n as f64 / medio as f64).powi(2);
            corte * sinc * bessel_i0(5.0 * borde.max(0.0).sqrt()) / bessel_i0(5.0)
        })
        .collect();
    let suma: f64 = filtro.iter().sum();
    filtro.iter_mut().for_each(|h| *h *= sube as f64 / suma);

    let largo = (x.len() as i64 * sube + baja - 1) / baja;
    (0..largo)
        .map(|m| {
            let centro = m * baja;
            let primero = (centro - medio + sube - 1).div_euclid(sube).max(0);
            let ultimo = (centro + medio).div_euclid(sube).min(x.len() as i64 - 1);
            (primero..=ultimo).map(|k| x[k as usize] as f64 * filtro[(centro - k * sube + medio) as usize]).sum::<f64>()
                as f32
        })
        .collect()
}

fn mcd(a: u32, b: u32) -> u32 {
    if b == 0 { a } else { mcd(b, a % b) }
}

fn bessel_i0(x: f64) -> f64 {
    let (mut termino, mut suma) = (1.0, 1.0);
    for k in 1..40 {
        termino *= (x / (2.0 * k as f64)).powi(2);
        suma += termino;
    }
    suma
}

/// La fracción con denominador de hasta `tope` más cercana a `x`.
pub fn fraccion(x: f64, tope: u32) -> (u32, u32) {
    let error = |d: u32| (x - (x * d as f64).round() / d as f64).abs();
    let d = (1..=tope).min_by(|a, b| error(*a).total_cmp(&error(*b))).unwrap_or(1);
    let n = (x * d as f64).round() as u32;
    let g = mcd(n, d);
    (n / g, d / g)
}

/// Energía nueva que aparece en cada cuadro (hop de 128 muestras a 22050 Hz), entre 0 Hz y `bandas` bandas.
pub fn flujo(x: &[f32], bandas: usize) -> Vec<f64> {
    const VENTANA: usize = 1024;
    const SALTO: usize = 128;
    const RETRASO: usize = 4;
    let mut con_borde = vec![0f32; VENTANA / 2];
    con_borde.extend_from_slice(x);
    con_borde.extend(std::iter::repeat_n(0.0, VENTANA / 2));
    let sobra = (con_borde.len() - VENTANA) % SALTO;
    if sobra > 0 {
        con_borde.extend(std::iter::repeat_n(0.0, SALTO - sobra));
    }
    let hann: Vec<f32> =
        (0..VENTANA).map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / VENTANA as f32).cos()).collect();
    let peso: f32 = hann.iter().sum();
    let fft = RealFftPlanner::<f32>::new().plan_fft_forward(VENTANA);
    let (mut entrada, mut salida) = (fft.make_input_vec(), fft.make_output_vec());
    let cuadros = (con_borde.len() - VENTANA) / SALTO + 1;
    let magnitudes: Vec<Vec<f64>> = (0..cuadros)
        .map(|c| {
            let tramo = &con_borde[c * SALTO..c * SALTO + VENTANA];
            entrada.iter_mut().zip(tramo.iter().zip(&hann)).for_each(|(e, (x, h))| *e = x * h);
            fft.process(&mut entrada, &mut salida).expect("largos fijos");
            salida.iter().take(bandas).map(|z| (z.norm() / peso) as f64).collect()
        })
        .collect();
    let picos: Vec<f64> = magnitudes.iter().map(|m| m.iter().copied().fold(0.0, f64::max)).collect();
    let referencia = percentil(&picos, 95.0) + 1e-9;
    let logaritmo: Vec<Vec<f64>> =
        magnitudes.iter().map(|m| m.iter().map(|v| (200.0 * v / referencia).ln_1p()).collect()).collect();
    let mut resultado = vec![0.0; cuadros];
    for c in RETRASO..cuadros {
        let (ahora, antes) = (&logaritmo[c], &logaritmo[c - RETRASO]);
        let total: f64 = (0..ahora.len())
            .map(|f| {
                // comparar con el vecindario evita contar como energía nueva la de un vibrato
                let techo =
                    (f as i64 - 2..=f as i64 + 2).map(|k| antes[reflejar(k, antes.len())]).fold(f64::MIN, f64::max);
                (ahora[f] - techo).max(0.0)
            })
            .sum();
        resultado[c - RETRASO / 2] = total / ahora.len() as f64;
    }
    resultado
}

fn reflejar(k: i64, n: usize) -> usize {
    let n = n as i64;
    (if k < 0 {
        -k - 1
    } else if k >= n {
        2 * n - k - 1
    } else {
        k
    }) as usize
}

/// Triángulos parejos en la escala mel, de 60 Hz a 10,5 kHz a 22050 Hz: qué frecuencias de una transformada de `ventana`
/// muestras junta cada uno, y con cuánto peso.
pub fn bandas_mel(ventana: usize, cuantas: usize) -> Vec<Vec<(usize, f64)>> {
    let mel = |hz: f64| 2595.0 * (1.0 + hz / 700.0).log10();
    let (abajo, arriba) = (mel(60.0), mel(10500.0));
    let hz: Vec<f64> = (0..cuantas + 2)
        .map(|k| abajo + (arriba - abajo) * k as f64 / (cuantas + 1) as f64)
        .map(|m| 700.0 * (10f64.powf(m / 2595.0) - 1.0))
        .collect();
    let paso = 22050.0 / ventana as f64;
    hz.windows(3)
        .map(|b| {
            let peso = |f: f64| ((f - b[0]) / (b[1] - b[0]).max(1.0)).min((b[2] - f) / (b[2] - b[1]).max(1.0));
            let mut banda: Vec<(usize, f64)> =
                (0..=ventana / 2).map(|k| (k, peso(k as f64 * paso))).filter(|(_, p)| *p > 0.0).collect();
            if banda.iter().map(|(_, p)| p).sum::<f64>() < 1e-6 {
                banda = vec![((b[1] / paso).round() as usize, 1.0)];
            }
            let total: f64 = banda.iter().map(|(_, p)| p).sum();
            banda.into_iter().map(|(k, p)| (k, p / total)).collect()
        })
        .collect()
}

pub fn percentil(x: &[f64], p: f64) -> f64 {
    let mut orden = x.to_vec();
    orden.sort_by(f64::total_cmp);
    let pos = p / 100.0 * (orden.len() - 1) as f64;
    let abajo = pos.floor() as usize;
    let arriba = (abajo + 1).min(orden.len() - 1);
    orden[abajo] + (orden[arriba] - orden[abajo]) * (pos - abajo as f64)
}

pub fn mediana(x: &[f64]) -> f64 {
    percentil(x, 50.0)
}

/// Mediana móvil de ancho impar; en los bordes repite el último valor.
pub fn mediana_movil(x: &[f64], ancho: usize) -> Vec<f64> {
    let medio = (ancho / 2) as i64;
    (0..x.len() as i64)
        .map(|i| {
            let mut ventana: Vec<f64> =
                (i - medio..=i + medio).map(|k| x[k.clamp(0, x.len() as i64 - 1) as usize]).collect();
            let centro = ventana.len() / 2;
            *ventana.select_nth_unstable_by(centro, f64::total_cmp).1
        })
        .collect()
}

/// Promedio móvil de ancho impar; en los bordes repite el último valor.
pub fn promedio_movil(x: &[f64], ancho: usize) -> Vec<f64> {
    let medio = (ancho / 2) as i64;
    (0..x.len() as i64)
        .map(|i| {
            (i - medio..=i + medio).map(|k| x[k.clamp(0, x.len() as i64 - 1) as usize]).sum::<f64>() / ancho as f64
        })
        .collect()
}

/// Derivada por diferencias centradas, por muestra.
pub fn gradiente(x: &[f64]) -> Vec<f64> {
    let n = x.len();
    if n < 2 {
        return vec![0.0; n];
    }
    (0..n)
        .map(|i| match i {
            0 => x[1] - x[0],
            i if i == n - 1 => x[n - 1] - x[n - 2],
            i => (x[i + 1] - x[i - 1]) / 2.0,
        })
        .collect()
}

/// Interpolación lineal de los puntos `(xs, ys)`, plana fuera del rango.
pub fn interpolar(x: f64, xs: &[f64], ys: &[f64]) -> f64 {
    let i = xs.partition_point(|v| *v <= x);
    if i == 0 {
        return ys[0];
    }
    if i == xs.len() {
        return ys[ys.len() - 1];
    }
    ys[i - 1] + (ys[i] - ys[i - 1]) * (x - xs[i - 1]) / (xs[i] - xs[i - 1])
}

/// Picos con altura, separación y prominencia mínimas. Devuelve sus índices en orden.
pub fn picos(x: &[f64], altura: f64, separacion: usize, prominencia: f64) -> Vec<usize> {
    let mut candidatos = Vec::new();
    let mut i = 1;
    while i + 1 < x.len() {
        if x[i - 1] < x[i] {
            let mut fin = i + 1;
            while fin < x.len() - 1 && x[fin] == x[i] {
                fin += 1;
            }
            if x[fin] < x[i] {
                candidatos.push((i + fin - 1) / 2);
                i = fin;
            }
        }
        i += 1;
    }
    candidatos.retain(|&k| x[k] >= altura);

    // los más altos mandan: cada uno descarta a los vecinos que tenga demasiado cerca
    let mut por_altura: Vec<usize> = (0..candidatos.len()).collect();
    por_altura.sort_by(|a, b| x[candidatos[*b]].total_cmp(&x[candidatos[*a]]));
    let mut vive = vec![true; candidatos.len()];
    for &p in &por_altura {
        if vive[p] {
            for (q, sigue) in vive.iter_mut().enumerate() {
                if q != p && candidatos[q].abs_diff(candidatos[p]) < separacion {
                    *sigue = false;
                }
            }
        }
    }
    candidatos
        .into_iter()
        .zip(vive)
        .filter(|&(k, sigue)| {
            let valle = |lado: &mut dyn Iterator<Item = usize>| {
                lado.map(|j| x[j]).take_while(|v| *v <= x[k]).fold(x[k], f64::min)
            };
            sigue && x[k] - valle(&mut (0..k).rev()).max(valle(&mut (k + 1..x.len()))) >= prominencia
        })
        .map(|(k, _)| k)
        .collect()
}

pub fn rms(x: &[f32]) -> f64 {
    if x.is_empty() {
        return 0.0;
    }
    (x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len() as f64).sqrt()
}
