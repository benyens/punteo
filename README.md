# Punteo

App para Mac y Windows que saca la tab de un solo desde un mp3. Separa los instrumentos, deduce la afinación, transcribe con bends, ligados y acordes, y deja practicar encima con cámara lenta. También pasa a guitarra un solo de saxo, trompeta, clarinete, piano o voz. Si la canción no tiene solo, ayuda a improvisar uno, y sin canción sirve para aprender escalas. Todo corre en el computador.

## Instalar

**[Windows](https://github.com/benyens/punteo/releases/latest/download/Punteo-windows.exe)** (10 u 11): abre el `.exe`. Como no está firmado, Windows avisa: **Más información** y **Ejecutar de todas formas**. Separa con la tarjeta de video por Vulkan, de cualquier marca; sin una, usa el procesador y demora muchísimo más.

**[Mac](https://github.com/benyens/punteo/releases/latest/download/Punteo-mac.dmg)** (Apple Silicon): abre el `.dmg` y arrastra Punteo a Aplicaciones. Si macOS no la deja abrir:

```sh
xattr -dr com.apple.quarantine /Applications/Punteo.app
```

Se baja una sola vez. Cuando hay una versión nueva, al abrir Punteo aparece **Actualizar**: la instala y se vuelve a abrir, con tus canciones y tus correcciones como estaban. Para saberlo le pregunta a GitHub cuál es la última; aparte de eso y del modelo de abajo, no usa internet. En Mac puede pedir de nuevo el permiso de micrófono, porque la app no está firmada.

También puedes armarla en tu Mac, con [Rust](https://rustup.rs) y Homebrew:

```sh
git clone --recurse-submodules https://github.com/benyens/punteo
cd punteo
./armar-mac.command
```

El instalador de Windows se arma desde Linux con MinGW, sin Visual Studio ni el SDK de Vulkan. Los pasos están en `.github/workflows/apps.yml`, que con cada cambio en `main` prueba, arma y publica una versión.

La primera canción baja el modelo de separación, de 188 MB, una sola vez.

De cada canción se guarda tu archivo y, en FLAC, los instrumentos que suenan: entre 15 y 50 MB por un mp3 de 4 minutos. Lo que se escucha va sin comprimir, para que la cámara lenta y las vueltas caigan justo, pero se arma al abrirla y se borra al cambiar de canción o cerrar la app. En la lista se ve cuánto ocupan y se pueden borrar.

## Usar

1. Suelta la canción en la ventana. Se separa entera, una sola vez.
2. Elige uno de los solos que encontró, o arrastra sobre la canción para marcar el tramo. Con **Escuchar** la oyes antes de decidir.
3. Toca encima. Arrastra sobre la melodía de abajo para repetir un pedazo y agarra sus orillas para ajustarlo. **Acelerar** sube la velocidad 5% en cada vuelta. **Dejar de repetir**, `Esc` o un toque fuera del pedazo lo sueltan. La guitarra se puede dejar normal, baja (para seguirla mientras tocas), apagada o sola. En **Tab**, en su lugar suena una guitarra que toca lo que está escrito: sirve para oír qué entendió la app. El **metrónomo** sigue el pulso de la canción a cualquier velocidad, con acento donde parte el compás. El parlante de la derecha baja el volumen de toda la app, y queda así para la próxima vez.
4. Corrige lo que oyó mal. Cada nota suena al elegirla o cambiarla:
   - Toca una nota y el mástil muestra dónde más se puede hacer. Toca ahí para cambiarla de cuerda; el resto de la digitación se acomoda.
   - Escribe otro traste, usa **−** y **+**, o toca cualquier otro lugar del mástil para cambiar la nota.
   - Arrástrala para moverla en el tiempo o de cuerda, y agárrala de su orilla para alargarla. Se pega a los cuartos de beat y a las otras notas.
   - Toca una cuerda donde no hay nada y escribe el traste, o tócalo en el mástil, para agregar una nota.
   - Desde que escribes a mano, las demás se quedan donde están. Si pones una encima de otra, la reemplaza.
5. **Exportar** escribe Guitar Pro (`.gp5`), MIDI o texto.

Cuando una versión nueva oye mejor, las tabs de guitarra que ya tenías se sacan de nuevo al abrir la canción. Si corregiste alguna, te pregunta antes, porque esas correcciones se pierden.

### Afinaciones

La lista trae las más usadas, de 6 a 8 cuerdas. Con **Escribir otra…** pones la tuya, de la cuerda más grave a la más aguda: `DADGBE`, `E A E A D F#` o, con octavas, `E1 A1 E2`. Queda en la lista para otras canciones.

Si es más grave que la que se dedujo, el solo se escucha de nuevo para encontrar las notas que antes no podían ser de la guitarra, salvo que ya lo hayas corregido a mano. Lo más grave que se alcanza a oír es E1. Guitar Pro llega hasta 7 cuerdas; con 8, exporta en MIDI o en texto.

### Solos de otros instrumentos

Debajo del título se elige de quién sacar el solo: guitarra, vientos y otros, piano o voz. Aparecen los que suenan en la canción, y parte en el que lleva el solo. La tab sale para guitarra en afinación estándar; si el solo no cabe en el mástil, va una octava más abajo o más arriba y la app lo dice. Bajarlo, apagarlo o dejarlo solo funciona con el instrumento elegido.

El separador no distingue un viento de otro: si tocan dos a la vez, sale la línea del que más se oye. Del piano sale también lo que suena a la vez, hasta donde alcanza una mano en el mástil.

### Riffs

**Riffs**, arriba, busca los pedazos de guitarra que se repiten y da la tab de cada uno una sola vez. La primera vez demora unos segundos.

- La franja de la canción es el mapa: cada letra es un riff, y se ve dónde va y cuántas veces. Toca un pedazo, o su botón, para practicarlo; se repite solo.
- La tab sale de la vez que más se parece a las demás, y ahí mismo suena. Se corrige y se exporta igual que la de un solo, y cada riff guarda lo suyo. La afinación es una para todos.
- Un riff dura entre 2 y 17 segundos y puede tener cualquier cantidad de pulsos, así que sirve para compases raros. Si dos guitarras tocan cosas distintas a la vez, salen juntas.

### Tono

**Tono** dice con qué perillas de un ampli suena parecida la guitarra de ese solo, o la de ese riff: ganancia, bajos, medios, agudos y reverb, de 0 a 10, y el delay en milisegundos y en figuras. Son para copiarlas en el plugin que uses.

Es un punto de partida. Supone un ampli de tres bandas con todo neutro en 5, y cada perilla lleva pintado hasta dónde se puede equivocar: la que menos se deja oír es la de bajos. No distingue un ampli de otro, ni oye chorus, wah u otros efectos.

### Nota a nota

**Nota a nota** detiene la canción, marca qué tocar y avanza cuando lo tocas bien. Si suena otra nota, dice cuál. Un bend cuenta cuando llega arriba, y un acorde cuando están sus notas. ← y → pasan de una nota a otra, y con espacio se escucha cómo va esa parte antes de seguir donde ibas. Si estás repitiendo un pedazo, da vueltas ahí.

Necesita la guitarra enchufada a una interfaz de audio, mejor con señal limpia. La entrada se elige una vez, y de una interfaz con varias usa la que trae sonido. En Mac pide permiso de micrófono.

### Improvisar

**Improvisar**, arriba, cambia la tab por los acordes de la canción entera, sin guitarra de fondo.

- El mástil muestra la escala en una sola posición, y las flechas pasan a la siguiente. Lo relleno son las notas del acorde que suena (la raíz, cuadrada). Poco antes de cada cambio, un aro marca las del que sigue.
- **Dame una frase** inventa cuatro compases en esa posición, o los que estés repitiendo (hasta ocho), y los toca con la canción. El ritmo y el dibujo salen de lo que cantan o tocan en ella; las notas, de la escala y los acordes. **Otra frase** prueba de nuevo.
- Toca un acorde que no sea para corregirlo, ahí o en toda la canción. La escala se cambia abajo del mástil, y las notas de la frase se corrigen y se exportan igual que las de un solo.

### Escalas

**Practicar escalas**, en el inicio, no necesita canción. Se elige la raíz, una escala o un arpegio, y la posición.

- El mástil la muestra entera, con las otras posiciones más tenues. La raíz va cuadrada y lo relleno es del acorde. Cada nota dice su nombre o su grado, contando desde la raíz, y suena al tocarla.
- El ejercicio sale en tab: subir y bajar, en terceras, de a tres o de a cuatro. Suena sobre dos acordes que hacen notar el color de la escala, con metrónomo; la velocidad es el tempo. Con **Solo los acordes** queda el fondo para improvisar.
- **De memoria** pide grados al azar, uno por cuerda, y el mástil los muestra recién cuando suenan. Con **Nota a nota** espera a que los encuentres.
- **Exportar** lleva el ejercicio a Guitar Pro, MIDI o texto.

| Tecla | Hace |
|---|---|
| Espacio | tocar y pausar |
| ← → | un segundo atrás o adelante; con una nota elegida, a la vecina |
| ↑ ↓ | velocidad; con una nota elegida, la cambia de cuerda |
| Enter | elegir la nota que está sonando |
| 0 a 24 | cambiar el traste de la elegida |
| A | agregar una nota donde va la canción |
| Esc | soltar la nota elegida, o dejar de repetir |
| Suprimir | borrar la nota elegida |
| ⌘Z o Ctrl+Z | deshacer |
| L | repetir el compás, o cuatro al improvisar |
| G | bajar, apagar o dejar solo el instrumento, u oír la tab |
| M | metrónomo |
| − + | volumen de toda la app |
| N | nota a nota |
| T | tono |
| , . | en los riffs, el anterior o el siguiente |
| F | al improvisar, otra frase; de memoria, otras notas |
| , . | al improvisar o con escalas, bajar o subir de posición |

## Por dentro

```
separador   separar(audio) -> seis pistas            C++ y GPU: Metal en Mac, Vulkan en Windows
nucleo      escuchar(pistas) -> Resumen              afinación, pulso, acordes, escala, quién lleva los solos
            Cancion::nueva(instrumento, pista, resumen)
            cancion.transcribir(tramo, afinacion)    las notas, un Analisis; no se modifica nunca
            cancion.riffs(afinacion)                 los pedazos que se repiten, dónde va cada uno y sus notas
            cancion.tono(analisis, cambios, veces)   en qué están las perillas del ampli, y el delay
            corregir(analisis, cambios) -> Tab       cuerda y traste, con tus cambios
            inventar(pedido) -> Analisis             una frase; con la misma semilla, siempre la misma
            estudio.leccion(afinacion, posicion)     un ejercicio de una escala, con sus acordes de fondo
            sonar(notas)                             para oír lo que está escrito
            exportar(tab, formato)
            Oyente::esperar(notas), oir(bloque)      ¿sonó lo que tenía que sonar?
app         ventana, archivos y audio                Tauri; la interfaz está en app/ui
entrenar    las redes propias                    Python; solo hace falta para cambiarlas
referencia  la primera versión, en Python            se borra cuando el port esté probado con discos reales
```

El núcleo no toca disco, red ni ventana, así que se prueba entero sin abrir la app: `cargo test -p nucleo`. Todo el código `unsafe` está en `separador/src/lib.rs`.

## Qué tan bien oye

Medido contra guitarristas reales, con cada nota anotada; cuenta como acierto la altura correcta con el ataque a menos de 50 ms. Entre paréntesis, lo que daba la versión 0.3.8.

| Caso | De lo que escribe, está bien | De lo que suena, lo encuentra |
|---|---|---|
| Solos, guitarra acústica (30 piezas) | 91% (92%) | 95% (91%) |
| Los mismos, con distorsión simulada | 87% (82%) | 95% (90%) |
| Acompañamiento con acordes (30 piezas) | 90% (80%) | 91% (73%) |
| Los mismos, con distorsión simulada | 79% (69%) | 85% (40%) |
| 10 acompañamientos bajados al rango de una de 7 cuerdas, con esa afinación elegida | 86% (76%) | 89% (59%) |
| Los mismos, con distorsión simulada | 70% (61%) | 82% (36%) |
| Solo eléctrico con amplificador y bends de un tono | 92% (92%) | 97% (97%) |
| Riff con acordes, eléctrica con amplificador | 82% (71%) | 72% (54%) |

Las seis primeras filas son de un guitarrista que no se usó para entrenar ni para elegir umbrales, aunque toca las mismas progresiones que los demás. Las dos últimas sí se miraron, y en el riff se descuenta que su anotación viene corrida 50 ms. Son guitarras solas: en un disco hay que sumarle lo que ensucie la separación.

En los ataques de tres notas de esos acompañamientos, salen las tres y ninguna de más el 76% de las veces, y el 59% con distorsión; antes, el 35% y el 5%.

De cómo se toca cada nota: en 42 licks de guitarra eléctrica anotados, con redes que no habían visto ese lick, encuentra el 78% de los hammer-on y pull-off, y de los que marca, el 74% lo es; en la versión 0.3.10 eran el 29% y el 30%. De los slides encuentra 4 de cada 10 y acierta en la mitad; antes, ninguno. Los que se le pasan son casi todos de uno o dos trastes. Tres de esos licks, mezclados con batería, bajo y órgano y vueltos a separar, dieron lo mismo que solos.

Las perillas del tono se midieron con tres guitarras reales grabadas sin ampli, pasadas por uno cuyas perillas se conocen: se equivoca en 1,2 puntos en la ganancia y en los medios, 1,6 en los agudos y 1,8 en los bajos. En siete grabaciones con amplis de verdad, poner lo que dice deja el espectro a 5 dB del original; dejar todo en 5, a 9. El delay lo encontró en las 29 grabaciones donde se agregó uno, con el tiempo exacto. En tres de ellas, mezcladas con una banda, pasadas a mp3 de 128 kbps y separadas de nuevo, el tiempo salió igual, pero la mezcla quedó hasta en la mitad.

Los riffs se midieron en 23 canciones armadas para eso, de 6 a 8 cuerdas y en compases de 3, 4, 5 y 7, donde cada repetición se tocó distinta: el 98% de los que encuentra tiene el largo correcto, y el mapa acierta cerca del 90%. Con canciones de discos no está medido.

Los solos de viento se midieron en discos de verdad, de 1938 a 1999, ya separados: 12 solos de saxo, trompeta, trombón y clarinete, con el ataque a menos de 80 ms. De lo que escribe, el 93% está bien, y encuentra el 91% de lo que suena. Esos 12 se usaron para ajustar los pesos; ajustando con siete y probando con los otros cinco, el promedio de ambos números da 89%. De piano hay un solo caso medido (93% y 85%) y de vibráfono otro (75% y 59%). La voz no está medida.

La afinación salió bien en esas 30 piezas, pero todas están en estándar. Bajando a propósito 22 acompañamientos donde la sexta suena al aire, la reconoce en 7 si bajan medio tono y en 7 si bajan dos y medio; en 36 riffs de rock sintéticos, de 6 a 8 cuerdas, acierta siempre la cuerda más grave. Con la misma cuerda grave suele confundir una de 7 cuerdas con una de 6 en Drop B. Si no alcanza a oír la más grave supone la más común y lo dice: "Por confirmar".

La cuerda exacta calza con la del guitarrista en 6 de cada 10 notas de un solo; el resto suele ser otra posición donde también se puede tocar. Para eso están las correcciones.

Los acordes se midieron en 180 acompañamientos reales, dejando fuera del ajuste las canciones y los guitarristas con que se prueba: raíz y tercera salen bien entre el 65% y el 78% del tiempo. Con rock y cantautores anda bastante mejor que con funk y jazz. La tonalidad sale bien en 8 de cada 10. En una canción con banda no está medido.

Lo más flojo: los slides cortos, los acordes de cuatro o más notas con mucha distorsión, y las cuerdas que suenan solas al mover la mano con mucha ganancia, que a veces escribe como notas.

En vivo, con otros tres guitarristas que no se usaron para ajustar, acepta el 92% de las notas que duran más de un cuarto de segundo y el 94% de los acordes, sin contar que al tocar uno puede repetirla. Demora unos 40 ms en una nota sola y 90 en un acorde, más lo que agregue la interfaz. Una nota equivocada por un semitono se le pasa entre el 2% y el 5% de las veces; un acorde distinto que comparte notas, el 18%. Con distorsión le cuesta notar una nota repetida.

Las grabaciones son de [GuitarSet](https://zenodo.org/records/3371780) y [GOAT](https://github.com/JackJamesLoth/GOAT-Dataset), y las notas de los solos de jazz, de la [Weimar Jazz Database](https://jazzomat.hfm-weimar.de). Para los ligados y los slides se usaron los ejercicios de [guitar_style_dataset](https://github.com/magcil/guitar_style_dataset) y unos [licks anotados](https://github.com/agneyakerure/musi6201-guitar-playing-technique-detection). Sirvieron para medir, ajustar y entrenar; no vienen en el repo ni en la app.

## Créditos

Código MIT. El modelo de separación es BS-RoFormer SW, de jarredou; su autor no declara licencia, por eso no viene en el repo y conviene usarlo solo de forma personal. La red que oye varias cuerdas es propia (`entrenar/`) y aprendió de [GuitarSet](https://zenodo.org/records/3371780) (Xi, Bittner, Pauwels, Ye y Bello, 2018, CC BY 4.0) y de guitarras sintéticas. Las que distinguen la púa de un ligado o un slide también son propias, y aprendieron de guitar_style_dataset (Mitsou, Petrogianni y otros, 2024, MIT), de los licks y de guitarras sintéticas. La que lee las perillas aprendió solo de guitarras sintéticas. Dentro de la app van también Basic Pitch (Spotify, Apache 2.0), SwiftF0 (MIT), Beat This! (JKU Linz, MIT, exportado por beat-this-rs) y la tipografía Archivo (OFL).
