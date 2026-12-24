# sacasolos

Le pasas un mp3 y te devuelve la tab del solo: separa la guitarra, deduce la afinación, transcribe con bends y ligados, elige cuerda y traste, y arma un reproductor con cámara lenta. Todo corre en tu computador.

## Instalar (Mac)

```sh
brew install ffmpeg uv
cd sacasolos
uv tool install --python 3.12 ".[separar]"
```

La primera canción baja el modelo de separación (unos 700 MB) y el de pulso. Si la instalación reclama por un compilador, corre `xcode-select --install` y repite.

## Usar

```sh
sacasolos cancion.mp3 --desde 2:31 --hasta 3:05
```

Deja una carpeta con:

| Archivo | Qué es |
|---|---|
| `solo.html` | Reproductor: tab sincronizada, velocidad de 25 a 110% sin cambiar el tono, repetición de pedazos, canción / solo la guitarra / sin guitarra |
| `solo.gp5` | Para Guitar Pro, TuxGuitar o Songsterr |
| `solo.mid` | MIDI tal como se tocó, con los bends |
| `solo.txt` | Tab en texto |

Sin `--desde` y `--hasta` transcribe la canción entera y sugiere dónde podría haber solos. La separación queda guardada en `~/.cache/sacasolos`, así que volver a correr la misma canción es rápido.

En el reproductor: espacio toca y pausa, flechas izquierda y derecha mueven un segundo, arriba y abajo cambian la velocidad, `L` repite.

## Cuando algo sale mal

| Problema | Prueba |
|---|---|
| Se mezcla con otra guitarra | `--canal centro` (o `izq`, `der`) |
| Avisa que casi no quedó guitarra | `--sumar otras` (el separador a veces manda ahí los riffs muy graves) |
| Afinación equivocada | `--afinacion eb`, `drop-d`, o las notas: `--afinacion "C G C F A D"` |
| Faltan notas repetidas | `--sensibilidad 1.3` |
| Parte notas en dos | `--sensibilidad 0.8` |
| Compás o tempo mal | `--compas 7`, `--bpm 96` |
| Es un riff o acordes | `--modo acordes` |
| Muy lento | `--calidad rapido`, o `--solo-el-pedazo` |
| Ya tienes la guitarra aislada | `--ya-separada` |

## Cómo funciona

1. **Separar.** BS-Roformer SW (6 pistas) mediante `audio-separator`; con `--calidad rapido`, Demucs.
2. **Afinación.** El corrimiento en cents sale directo de la curva de altura. Las cuerdas se deducen de la nota más grave que se repite, la comodidad de los acordes y la nota más grave del bajo. Se descartan dos trampas: el bajo que se cuela y el zumbido una octava abajo que genera una quinta con distorsión.
3. **Notas.** En modo solo, SwiftF0 sigue la altura cada 8 ms y Basic Pitch marca los ataques. Un cambio de altura de menos de 40 ms es un salto de traste; más lento es bend o slide.
4. **Cuerda y traste.** Viterbi sobre cuerda, traste y posición de la mano. El audio no dice en qué cuerda se tocó: esto es la opción más cómoda.
5. **Ritmo.** Beat This! para beats y compases, y luego la subdivisión más simple que explique cada beat.

## Precisión medida

Con solos sintéticos hechos con muestras de guitarra real, de los que se conoce la respuesta (nota correcta con ataque a menos de 50 ms). No son discos de verdad: ahí espera menos.

| Caso | F1 de notas |
|---|---|
| Limpia | 0,99 |
| Distorsión, con restos de la banda | 0,98 |
| A 170 bpm | 0,96 |
| Mucha ganancia y mucha banda colada | 0,90 |
| Mezcla estéreo completa, separada de verdad, con guitarras rítmicas debajo | 0,91 |

El modo `acordes` es más débil: en quintas con distorsión casi todo lo que escribe está bien, pero encuentra cerca del 60% de las notas.

Los bends se detectan cerca del 90% de las veces. Lo más flojo es distinguir hammer-on y pull-off de una nota con púa: solo cerca de la mitad de los que marca lo son. Un tono abajo y drop D suenan igual en quintas, así que ahí propone una y avisa.

## Créditos

Código MIT. Incluye el modelo de [Basic Pitch](https://github.com/spotify/basic-pitch) (Spotify, Apache 2.0) y la tipografía Archivo (OFL). Los modelos que se bajan tienen sus propias licencias.
