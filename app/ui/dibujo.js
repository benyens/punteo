// Todo lo que se pinta en canvas. No guarda estado: recibe qué mostrar y lo dibuja.

const color = {};
export function leerColores() {
  const estilo = getComputedStyle(document.documentElement);
  for (const nombre of ["placa", "tinta", "suave", "dudosa", "rojo", "sobre-rojo", "niquel", "bronce", "compas", "palisandro", "veta", "traste", "hueso", "elegido"]) {
    color[nombre] = estilo.getPropertyValue("--" + nombre).trim();
  }
}

// el mástil es oscuro en los dos temas, así que sus colores no cambian con el modo
const MASTIL = { lisa: "#cfd6d3", entorchada: "#c39a55", suena: "#e5432a", sobreSuena: "#fff6ee", elegida: "#f3cf6b", tinta: "#14211d" };

const letra = (peso, tamano) => `${peso} ${tamano}px Archivo, system-ui, sans-serif`;
const BENDS = { 0.5: "¼", 1: "½", 1.5: "¾", 2: "1", 2.5: "1¼", 3: "1½", 3.5: "1¾", 4: "2" };

function lienzo(canvas) {
  const densidad = Math.min(3, devicePixelRatio || 1);
  const [ancho, alto] = [canvas.clientWidth, canvas.clientHeight];
  if (canvas.width !== Math.round(ancho * densidad) || canvas.height !== Math.round(alto * densidad)) {
    canvas.width = Math.round(ancho * densidad);
    canvas.height = Math.round(alto * densidad);
  }
  const g = canvas.getContext("2d");
  g.setTransform(densidad, 0, 0, densidad, 0, 0);
  g.clearRect(0, 0, ancho, alto);
  return { g, ancho, alto };
}

function linea(g, x1, y1, x2, y2) {
  g.beginPath();
  g.moveTo(x1, y1);
  g.lineTo(x2, y2);
  g.stroke();
}

/** Las entorchadas son más gruesas y de bronce; las lisas, de níquel. `cuerda` 0 es la más grave. */
function pincelDeCuerda(g, cuerda, total) {
  const lisa = cuerda >= total - 3;
  g.strokeStyle = lisa ? color.niquel : color.bronce;
  g.lineWidth = lisa ? 1.1 - 0.12 * (cuerda - (total - 3)) : 1.1 + 0.55 * (total - 3 - cuerda);
}

/** Lo que se lee en la tab: el traste, o el grado cuando hay que encontrarla de memoria. */
const rotulo = (nota) => nota.dice ?? nota.traste;

const suenaEn = (nota, t) => nota.ini <= t + 0.01 && nota.fin > t;

/** Cuáles notas van en rojo. */
const marcadas = (t, esperadas) => (nota) => (esperadas ? esperadas.includes(nota.id) : suenaEn(nota, t));

/** Dónde cae cada cosa en la tab; lo usan el dibujo y la detección de toques. */
export function geometriaTab(canvas, tab, t, zoom) {
  const alto = canvas.clientHeight;
  const cabezal = Math.round(canvas.clientWidth * 0.28);
  // aire para los botones, los bends de la primera cuerda y, al improvisar, los nombres de los acordes
  const arriba = Math.max(53, Math.min(72, alto * 0.24)) + (tab.acordes ? 24 : 0);
  const separacion = (alto - arriba - 38) / (tab.cuerdas.length - 1);
  return {
    cabezal,
    arriba,
    separacion,
    // los números crecen con la ventana: se leen de lejos, con la guitarra en las manos
    caja: Math.min(34, separacion * 0.86),
    x: (segundos) => cabezal + (segundos - t) * zoom,
    y: (cuerda) => arriba + (tab.cuerdas.length - 1 - cuerda) * separacion,
  };
}

export function notaEn(canvas, tab, t, zoom, x, y) {
  const geo = geometriaTab(canvas, tab, t, zoom);
  const candidatas = tab.notas
    .map((nota) => ({ nota, lejos: Math.hypot(geo.x(nota.ini) - x, geo.y(nota.cuerda) - y) }))
    .filter(({ lejos }) => lejos < Math.max(16, geo.caja * 0.8));
  return candidatas.sort((a, b) => a.lejos - b.lejos)[0]?.nota;
}

/** La orilla con que se alarga una nota, al final de su línea. */
function asaDe(geo, nota) {
  return { x: Math.max(geo.x(nota.fin), geo.x(nota.ini) + geo.caja * 0.75 + 8), y: geo.y(nota.cuerda) };
}

export function enSuAsa(canvas, tab, nota, t, zoom, x, y) {
  const asa = asaDe(geometriaTab(canvas, tab, t, zoom), nota);
  return Math.abs(asa.x - x) < 9 && Math.abs(asa.y - y) < 15;
}

/** La cuerda más cercana al puntero, y el segundo en que está. Fuera de las cuerdas no hay ninguna. */
export function puntoEn(canvas, tab, t, zoom, x, y) {
  const geo = geometriaTab(canvas, tab, t, zoom);
  const cuerda = Math.round((geo.y(0) - y) / geo.separacion);
  return cuerda >= 0 && cuerda < tab.cuerdas.length ? { cuerda, segundo: t + (x - geo.cabezal) / zoom } : null;
}

const sinFrase = (tab) => Boolean(tab.acordes) && tab.notas.length === 0;

/** Cuál acorde está bajo el puntero, por su índice. Con una frase a la vista, solo cuentan los nombres de arriba. */
export function acordeEn(canvas, tab, t, zoom, x, y) {
  const geo = geometriaTab(canvas, tab, t, zoom);
  if (!tab.acordes || (!sinFrase(tab) && y > geo.arriba - geo.caja)) return -1;
  const segundo = t + (x + 7 - geo.cabezal) / zoom;
  return tab.acordes.findIndex((a) => segundo >= a.desde && segundo < a.hasta);
}

/** Los nombres de los acordes sobre la tab o, si no hay frase, en grande para leerlos de lejos. */
function dibujarAcordes(g, tab, geo, { t, ancho, alto, acorde: elegido, sonando }) {
  const grande = sinFrase(tab);
  const nombre = grande ? Math.min(76, alto * 0.3) : 24;
  const base = grande ? alto * 0.5 : 42;
  tab.acordes.forEach((acorde, i) => {
    const [x1, x2] = [geo.x(acorde.desde) - 7, geo.x(acorde.hasta) - 7];
    if (x2 < 0 || x1 > ancho) return;
    const suena = t >= acorde.desde && t < acorde.hasta;
    if (i === elegido || (suena && grande)) {
      g.fillStyle = i === elegido ? color.elegido : color.compas;
      g.globalAlpha = i === elegido ? 1 : 0.4;
      g.fillRect(x1, 0, x2 - x1, grande ? alto : base + 12);
      g.globalAlpha = 1;
    }
    g.fillStyle = color.tinta;
    g.globalAlpha = sonando && acorde.hasta <= t ? 0.42 : 1;
    g.textAlign = "left";
    // un acorde corto se achica antes que montarse sobre el que sigue
    g.font = letra(750, nombre);
    const cabe = Math.min(1, Math.max(0.35, (x2 - x1 - 14) / g.measureText(acorde.nombre).width));
    g.font = letra(750, nombre * cabe);
    // y uno largo deja su nombre a la vista mientras suena
    const x = Math.max(x1 + 9, Math.min(14, x2 - 9 - g.measureText(acorde.nombre).width));
    g.fillText(acorde.nombre, x, base);
    if (grande) {
      g.font = letra(550, 17 * Math.max(0.8, cabe));
      g.fillStyle = color.suave;
      g.fillText(notasDe(acorde).join("  "), x + 2, base + 30, x2 - x1 - 14);
    }
    g.globalAlpha = 1;
  });
}

const NOMBRES = ["C", "C#", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B"];
export const nombreDeNota = (midi) => NOMBRES[midi % 12];
export const conOctava = (midi) => `${nombreDeNota(midi)}${Math.floor(midi / 12) - 1}`;

/** Las notas de un acorde, partiendo por su raíz. */
const notasDe = ({ raiz, papeles, notas }) =>
  notas.map((_, i) => (raiz + i) % 12)
    .filter((nota) => ["raiz", "acorde"].includes(papeles[nota]))
    .map((nota) => notas[nota]);

/** `esperadas`: al practicar, los id de las notas que hay que tocar ahora, que se marcan en vez de las que suenan.
 *  `vacio`: el lugar donde se va a poner una nota. `escrito`: lo que se lleva escrito de su traste, o del de la elegida. */
export function dibujarTab(canvas, tab, { t, zoom, bucle, elegida, vacio, escrito, acorde, sonando, vibrar, esperadas }) {
  const { g, ancho, alto } = lienzo(canvas);
  const geo = geometriaTab(canvas, tab, t, zoom);
  const cuerdas = tab.cuerdas.length;
  const fondo = geo.y(0);
  if (bucle && !tab.acordes) {
    g.fillStyle = color.elegido;
    g.globalAlpha = 0.42;
    g.fillRect(geo.x(bucle.desde), 0, (bucle.hasta - bucle.desde) * zoom, alto);
    g.globalAlpha = 1;
  }

  if (tab.acordes) dibujarAcordes(g, tab, geo, { t, ancho, alto, acorde, sonando });

  tab.pulso.beats.forEach((beat, i) => {
    const x = Math.round(geo.x(beat) - 7) + 0.5;
    if (x < -20 || x > ancho + 20) return;
    const compas = tab.pulso.unos.indexOf(i);
    g.strokeStyle = color.compas;
    g.globalAlpha = compas >= 0 ? 1 : 0.55;
    g.lineWidth = compas >= 0 ? 2 : 1;
    // sin cuerdas que cruzar, los beats son marcas al pie
    const parte = sinFrase(tab) ? fondo - (compas >= 0 ? 26 : 12) : geo.arriba - (compas >= 0 ? 10 : 0);
    linea(g, x, parte, x, compas >= 0 ? fondo + 10 : fondo);
    g.globalAlpha = 1;
    if (compas >= 0) {
      g.fillStyle = color.suave;
      g.font = letra(650, 13);
      g.textAlign = "left";
      g.fillText(compas + 1, x + 5, alto - 9);
    }
  });

  for (let cuerda = 0; cuerda < cuerdas && !sinFrase(tab); cuerda++) {
    const y = geo.y(cuerda);
    const vibra = vibrar && tab.notas.find((n) => n.cuerda === cuerda && suenaEn(n, t));
    pincelDeCuerda(g, cuerda, cuerdas);
    if (!vibra) {
      linea(g, 0, y, ancho, y);
      continue;
    }
    const amplitud = 2.6 * Math.exp(-(t - vibra.ini) * 3) * Math.sin(performance.now() / 22);
    g.beginPath();
    g.moveTo(0, y);
    for (let x = 0; x <= ancho; x += 6) g.lineTo(x, y + amplitud * Math.sin((3 * Math.PI * x) / ancho));
    g.stroke();
  }

  g.strokeStyle = color.rojo;
  g.lineWidth = 2;
  linea(g, geo.cabezal, 14, geo.cabezal, alto - 22);
  g.fillStyle = color.rojo;
  dibujarPua(g, geo.cabezal, 4, 18);
  if (bucle && tab.acordes) {
    // lo que queda fuera de la vuelta no va a sonar
    g.fillStyle = color.placa;
    g.globalAlpha = 0.72;
    g.fillRect(0, 0, geo.x(bucle.desde) - 8, alto);
    g.fillRect(geo.x(bucle.hasta) - 8, 0, ancho, alto);
    g.globalAlpha = 1;
  }
  if (sinFrase(tab)) return;
  const visibles = notasVisibles(g, tab, geo, ancho, marcadas(t, esperadas));
  // mientras suena, lo que ya pasó se aparta para que el ojo se quede con lo que viene
  const yaPaso = ({ ini, fin }) => (esperadas ? ini < t - 0.02 : sonando && fin <= t);
  const presencia = (v) => (!v.suena && yaPaso(v.nota) ? 0.42 : 1);
  for (const v of visibles) {
    g.strokeStyle = v.suena ? color.rojo : color.tinta;
    g.globalAlpha = v.suena ? 0.9 : 0.26 * presencia(v);
    g.lineWidth = Math.max(3, geo.caja * 0.13);
    linea(g, v.x, v.y, Math.max(v.x, v.xFin - 5), v.y);
  }
  // primero todas las cajas y después los signos, para que ninguna tape el bend de otra
  for (const v of visibles) dibujarNumero(g, v, geo, v.nota.id === elegida, presencia(v), v.nota.id === elegida && escrito);
  for (const v of visibles) {
    g.globalAlpha = presencia(v);
    dibujarSignos(g, v, geo, zoom);
  }
  g.globalAlpha = 1;
  const tomada = !sonando && !esperadas && visibles.find((v) => v.nota.id === elegida);
  if (tomada) {
    const { x, y } = asaDe(geo, tomada.nota);
    g.fillStyle = color.tinta;
    g.beginPath();
    g.roundRect(x - 3, y - 9, 6, 18, 3);
    g.fill();
  }
  if (vacio) dibujarVacio(g, geo, vacio, escrito);

  // las notas se desvanecen antes de llegar a los nombres de las cuerdas
  const borde = g.createLinearGradient(34, 0, 64, 0);
  borde.addColorStop(0, color.placa);
  borde.addColorStop(1, color.placa + "00");
  g.fillStyle = borde;
  g.fillRect(0, geo.arriba - geo.caja, 64, fondo - geo.arriba + 2 * geo.caja);
  g.font = letra(650, 14);
  g.textAlign = "left";
  g.fillStyle = color.suave;
  tab.cuerdas.forEach((nombre, cuerda) => g.fillText(nombre, 10, geo.y(cuerda) + 5));
}

/** Una púa con la punta hacia abajo: `x` es su centro e `y` su borde de arriba. */
function dibujarPua(g, x, y, ancho) {
  const e = ancho / 54;
  g.beginPath();
  g.moveTo(x, y + 54 * e);
  g.bezierCurveTo(x - 8 * e, y + 54 * e, x - 27 * e, y + 24 * e, x - 27 * e, y + 12 * e);
  g.bezierCurveTo(x - 27 * e, y + 3 * e, x - 15 * e, y, x, y);
  g.bezierCurveTo(x + 15 * e, y, x + 27 * e, y + 3 * e, x + 27 * e, y + 12 * e);
  g.bezierCurveTo(x + 27 * e, y + 24 * e, x + 8 * e, y + 54 * e, x, y + 54 * e);
  g.fill();
}

function notasVisibles(g, tab, geo, ancho, suena) {
  const ultimaEn = [];
  const todas = tab.notas.map((nota) => {
    const v = { nota, x: geo.x(nota.ini), xFin: geo.x(nota.fin), y: geo.y(nota.cuerda), suena: suena(nota), hueco: Infinity };
    const previa = ultimaEn[nota.cuerda];
    if (previa) {
      v.previa = previa;
      v.hueco = v.x - previa.x;
      previa.hueco = Math.min(previa.hueco, v.hueco);
    }
    ultimaEn[nota.cuerda] = v;
    return v;
  });
  g.font = letra(700, geo.caja * 0.82);
  return todas
    .filter((v) => v.xFin > -60 && v.x < ancho + 60)
    .map((v) => {
      // las notas muy seguidas se achican antes que montarse
      const natural = Math.max(geo.caja * 0.86, g.measureText(rotulo(v.nota)).width + geo.caja * 0.27);
      const escala = Math.min(1, Math.max(0.62, (v.hueco - 1) / natural));
      return Object.assign(v, { escala, ancho: natural * escala });
    });
}

function dibujarVacio(g, geo, { ini, cuerda }, escrito) {
  const [x, y, caja] = [geo.x(ini), geo.y(cuerda), geo.caja];
  g.fillStyle = color.elegido;
  g.strokeStyle = color.tinta;
  g.lineWidth = 2;
  g.beginPath();
  g.roundRect(x - caja / 2, y - caja / 2, caja, caja, 4);
  g.fill();
  g.setLineDash([4, 3]);
  g.stroke();
  g.setLineDash([]);
  g.fillStyle = color.tinta;
  g.font = letra(700, caja * 0.82);
  g.textAlign = "center";
  g.textBaseline = "middle";
  g.fillText(escrito || "?", x, y + 1);
  g.textBaseline = "alphabetic";
}

function dibujarNumero(g, { nota, x, y, ancho, escala, suena }, geo, elegida, presencia, escrito) {
  const caja = geo.caja;
  const dudosa = nota.fuerza < 0.5 && !suena && !elegida;
  g.globalAlpha = 1;
  g.fillStyle = suena ? color.rojo : elegida ? color.elegido : color.placa;
  g.beginPath();
  g.roundRect(x - ancho / 2, y - caja / 2, ancho, caja, 4);
  g.fill();
  g.globalAlpha = presencia;
  if (elegida) {
    g.strokeStyle = color.tinta;
    g.lineWidth = 2;
    g.stroke();
  } else if (dudosa) {
    // como la palabra que el corrector no conoce: el gris solo no alcanza a decirlo
    g.strokeStyle = color.dudosa;
    g.lineWidth = 2;
    g.setLineDash([2, 2.5]);
    linea(g, x - ancho * 0.32, y + caja * 0.47, x + ancho * 0.36, y + caja * 0.47);
    g.setLineDash([]);
  }
  g.fillStyle = suena ? color["sobre-rojo"] : dudosa ? color.dudosa : color.tinta;
  g.font = letra(700, caja * 0.82 * escala);
  g.textAlign = "center";
  g.textBaseline = "middle";
  g.fillText(escrito || rotulo(nota), x, y + 1);
  g.textBaseline = "alphabetic";
}

function dibujarSignos(g, { nota, previa, x, xFin, y, ancho, suena }, geo, zoom) {
  const caja = geo.caja;
  g.strokeStyle = color.tinta;
  g.lineWidth = 1.6;
  if (previa && nota.ligada) {
    const alto = y - caja * 0.58;
    g.beginPath();
    g.moveTo(previa.x, alto);
    g.quadraticCurveTo((previa.x + x) / 2, alto - 12, x, alto);
    g.stroke();
  } else if (previa && nota.slide) {
    const sentido = nota.traste > previa.nota.traste ? 1 : -1;
    linea(g, x - ancho / 2 - 11, y + 6 * sentido, x - ancho / 2 - 1, y - 6 * sentido);
  }
  if (nota.bend > 0) {
    // la curva es la altura medida en el audio, no un dibujo genérico
    const semitono = Math.min(18, geo.separacion * 0.6);
    const base = y - caja / 2 - 1;
    g.strokeStyle = suena ? color.rojo : color.tinta;
    g.lineWidth = 2.4;
    g.lineJoin = "round";
    g.beginPath();
    for (const [segundos, semitonos] of nota.curva) g.lineTo(x + segundos * zoom, base - semitonos * semitono);
    g.stroke();
    // la cifra va donde el bend termina de subir
    const tope = Math.max(...nota.curva.map(([, semitonos]) => semitonos));
    const [cuando, cuanto] = nota.curva.find(([, semitonos]) => semitonos >= 0.92 * tope) ?? [0, 0];
    g.fillStyle = g.strokeStyle;
    g.font = letra(700, Math.max(13, caja * 0.46));
    g.textAlign = "center";
    g.fillText(BENDS[nota.bend] ?? (nota.bend / 2).toFixed(1), x + cuando * zoom + 2, base - cuanto * semitono - 6);
  } else if (nota.vibrato) {
    g.strokeStyle = suena ? color.rojo : color.suave;
    g.lineWidth = 1.8;
    g.beginPath();
    for (let q = x + ancho / 2 + 3; q < xFin - 3; q += 2) g.lineTo(q, y - caja * 0.62 + 2.4 * Math.sin((q - x) / 3.4));
    g.stroke();
  }
}

/** Trastes que hay que mostrar para que quepa el solo entero, con al menos 11 de ancho. */
export function rangoDeTrastes(notas) {
  const pisados = notas.map((n) => n.traste).filter((traste) => traste > 0);
  let desde = Math.max(0, Math.min(24, ...pisados) - 1);
  let hasta = Math.min(24, Math.max(0, ...pisados) + 1);
  if (notas.some((n) => n.traste === 0)) desde = 0;
  while (hasta - desde < 11) {
    if (hasta < 24) hasta++;
    else desde--;
  }
  return [desde, hasta];
}

/** Al improvisar, el mástil se queda quieto mientras cambia la posición; solo salta una vez, hacia el cuerpo. */
const rangoDePosicion = ({ hasta }) => (hasta <= 14 ? [0, 14] : [9, 21]);

/** El mástil visible, con los trastes cada vez más juntos hacia el cuerpo, como en uno de verdad. */
function geometriaMastil(canvas, tab, [desde, hasta]) {
  const [ancho, alto] = [canvas.clientWidth, canvas.clientHeight];
  const izquierda = desde === 0 ? 46 : 18;
  const largo = (traste) => 1 - 2 ** (-traste / 12);
  const arriba = Math.max(14, alto * 0.13);
  const separacion = (alto - arriba - Math.max(29, alto * 0.2)) / (tab.cuerdas.length - 1);
  const x = (traste) => izquierda + ((largo(traste) - largo(desde)) / (largo(hasta) - largo(desde))) * (ancho - izquierda - 12);
  const masAngosto = x(hasta) - x(hasta - 1);
  return {
    ancho,
    alto,
    desde,
    hasta,
    izquierda,
    arriba,
    separacion,
    // dos dedos vecinos no se montan, salvo en la ventana más chica
    radio: Math.max(9, Math.min(16, separacion * 0.49, masAngosto * 0.46)),
    x,
    y: (cuerda) => arriba + (tab.cuerdas.length - 1 - cuerda) * separacion,
    /** Donde va el dedo: en medio del casillero, o a la izquierda de la cejuela si es al aire. */
    dedo: (traste) => (traste === 0 ? izquierda - 24 : (x(traste - 1) + x(traste)) / 2),
  };
}

const rangoALaVista = (tab, { eleccion, posicion }) =>
  posicion && !eleccion?.lugares ? rangoDePosicion(posicion) : rangoDeTrastes([...tab.notas, ...(eleccion?.lugares ?? [])]);

/** La cuerda y el traste bajo el puntero, si hay. */
export function lugarEn(canvas, tab, vista, x, y) {
  const geo = geometriaMastil(canvas, tab, rangoALaVista(tab, vista));
  const cuerda = Math.round((geo.y(0) - y) / geo.separacion);
  if (cuerda < 0 || cuerda >= tab.cuerdas.length) return null;
  for (let traste = geo.desde; traste <= geo.hasta; traste++) {
    // el primero solo se ve entero cuando es la cuerda al aire
    if (x < geo.x(traste)) return traste > 0 && traste === geo.desde ? null : { cuerda, traste };
  }
  return null;
}

/** `eleccion`: la nota que se corrige con los `lugares` donde suena igual o, para poner una, la `cuerda` en que va.
 *  `posicion`: la que se improvisa. */
export function dibujarMastil(canvas, tab, t, { eleccion, posicion, bucle, esperadas, destello, ver, deMemoria }) {
  const { g, ancho, alto } = lienzo(canvas);
  const improvisa = posicion && !eleccion;
  const geo = geometriaMastil(canvas, tab, rangoALaVista(tab, { eleccion, posicion }));
  const cuerdas = tab.cuerdas.length;
  if (improvisa) {
    g.fillStyle = color.veta;
    const izquierda = posicion.desde <= 0 ? 0 : geo.x(posicion.desde - 1);
    g.fillRect(izquierda, 0, geo.x(posicion.hasta) - izquierda, alto);
  }
  dibujarMadera(g, geo, cuerdas);
  for (let cuerda = 0; cuerda < cuerdas; cuerda++) {
    pincelDeCuerda(g, cuerda, cuerdas);
    g.strokeStyle = cuerda >= cuerdas - 3 ? MASTIL.lisa : MASTIL.entorchada;
    linea(g, geo.desde === 0 ? geo.izquierda : 0, geo.y(cuerda), ancho, geo.y(cuerda));
  }

  const circulo = (cuerda, traste, { relleno, borde, texto, punteado, cuadrado, dice = traste }) => {
    const [cx, cy] = [geo.dedo(traste), geo.y(cuerda)];
    g.beginPath();
    if (cuadrado) g.roundRect(cx - geo.radio, cy - geo.radio * 0.92, geo.radio * 2, geo.radio * 1.84, 4);
    else g.arc(cx, cy, geo.radio, 0, 7);
    g.fillStyle = relleno;
    g.fill();
    if (borde) {
      g.strokeStyle = borde;
      g.lineWidth = 2;
      g.setLineDash(punteado ? [4, 3] : []);
      g.stroke();
      g.setLineDash([]);
    }
    g.fillStyle = texto;
    g.font = letra(700, Math.round(geo.radio * 1.2));
    g.textAlign = "center";
    g.textBaseline = "middle";
    g.fillText(dice, cx, cy + 0.5);
    g.textBaseline = "alphabetic";
  };

  if (eleccion) {
    const enLaCuerda = () => Array.from({ length: geo.hasta - geo.desde + 1 }, (_, i) => ({ cuerda: eleccion.cuerda, traste: geo.desde + i }));
    for (const { cuerda, traste } of eleccion.lugares ?? enLaCuerda().filter(({ traste }) => traste === 0 || traste > geo.desde)) {
      const actual = cuerda === eleccion.nota?.cuerda;
      circulo(cuerda, traste, actual
        ? { relleno: MASTIL.elegida, texto: MASTIL.tinta }
        : { relleno: color.palisandro, borde: MASTIL.elegida, texto: color.hueso, punteado: true });
    }
    return;
  }

  if (destello) {
    // la nota que recién salió bien se despide con un aro que se abre
    g.globalAlpha = 1 - destello.avance;
    for (const { cuerda, traste } of destello.notas) aro(g, geo, cuerda, traste, MASTIL.elegida, 14 * destello.avance);
    g.globalAlpha = 1;
  }
  const suena = marcadas(t, esperadas);
  if (tab.grados) return dibujarEscala(g, tab, geo, t, { posicion, circulo, suena, ver, deMemoria, esperando: Boolean(esperadas) });
  if (improvisa) return dibujarPosicion(g, tab, geo, t, { posicion, bucle, circulo, suena });

  // la que suena y los cuatro ataques que vienen, cada vez más tenues
  const proximas = tab.notas.filter((n) => suena(n) || ((esperadas ? n.ini : n.fin) > t && n.ini < t + 3));
  const ataques = [...new Set(proximas.map((n) => n.ini))].slice(0, 5);
  const puestas = new Set();
  const visibles = [];
  for (const nota of proximas) {
    const turno = ataques.indexOf(nota.ini);
    const lugar = `${nota.cuerda}-${nota.traste}`;
    if (turno < 0 || puestas.has(lugar)) continue;
    puestas.add(lugar);
    visibles.push({ nota, turno, suena: suena(nota) });
  }
  // de la más lejana a la que suena, para que la importante quede encima
  for (const { nota, turno, suena } of visibles.reverse()) {
    g.globalAlpha = suena ? 1 : [1, 0.8, 0.6, 0.45, 0.32][turno];
    circulo(nota.cuerda, nota.traste, suena
      ? { relleno: MASTIL.suena, texto: MASTIL.sobreSuena }
      : { relleno: color.palisandro, borde: color.hueso, texto: color.hueso });
    g.globalAlpha = 1;
  }
}

/** Lo que se estudia, en todo el mástil: las otras posiciones quedan tenues. De memoria solo se ven las raíces y lo que
 *  suena, y esperando que la toquen ni eso. `ver`: "nombre" o "grado". */
function dibujarEscala(g, tab, geo, t, { posicion: { desde, hasta }, circulo, suena, ver, deMemoria, esperando }) {
  const lugar = (cuerda, traste) => tab.grados[(tab.afinacion.cuerdas[cuerda] + traste) % 12];
  for (let cuerda = 0; cuerda < tab.cuerdas.length; cuerda++) {
    for (let traste = geo.desde === 0 ? 0 : geo.desde + 1; traste <= geo.hasta; traste++) {
      const que = lugar(cuerda, traste);
      const raiz = que?.grado === "1";
      if (!que || (deMemoria && !raiz)) continue;
      g.globalAlpha = traste >= desde && traste <= hasta ? 1 : 0.28;
      circulo(cuerda, traste, que.del_acorde
        ? { relleno: color.hueso, texto: color.palisandro, cuadrado: raiz, dice: que[ver] }
        : { relleno: color.palisandro, borde: color.hueso, texto: color.hueso, dice: que[ver] });
    }
  }
  g.globalAlpha = 1;
  if (deMemoria && esperando) return;
  const viene = tab.notas.find((n) => n.ini > t + 0.02 && n.ini < t + 1.5 && !suena(n));
  if (viene && !deMemoria && !esperando) aro(g, geo, viene.cuerda, viene.traste, MASTIL.suena);
  for (const { cuerda, traste } of tab.notas.filter(suena)) {
    const que = lugar(cuerda, traste);
    circulo(cuerda, traste, { relleno: MASTIL.suena, texto: MASTIL.sobreSuena, cuadrado: que.grado === "1", dice: que[ver] });
  }
}

/** Las notas de la escala en una posición, según lo que son en el acorde que suena, y encima la frase. */
function dibujarPosicion(g, tab, geo, t, { posicion: { desde, hasta }, bucle, circulo, suena }) {
  const suenaA = (segundo) => tab.acordes.find((a) => segundo < a.hasta);
  const ahora = suenaA(t) ?? tab.acordes.at(-1);
  // al final de la vuelta, el acorde que sigue es el del principio
  const daLaVuelta = bucle && t < bucle.hasta && ahora.hasta >= bucle.hasta - 0.05;
  const [cambio, sigue] = daLaVuelta ? [bucle.hasta, suenaA(bucle.desde)] : [ahora.hasta, suenaA(ahora.hasta)];
  const anticipo = sigue ? Math.max(0, 1 - (cambio - t) / 1.2) : 0;
  const esDe = (acorde, nota) => ["raiz", "acorde"].includes(acorde.papeles[nota]);
  const nota = (cuerda, traste) => (tab.afinacion.cuerdas[cuerda] + traste) % 12;
  for (let cuerda = 0; cuerda < tab.cuerdas.length; cuerda++) {
    for (let traste = desde; traste <= hasta; traste++) {
      const suya = nota(cuerda, traste);
      const papel = ahora.papeles[suya];
      const dice = ahora.notas[suya];
      if (esDe(ahora, suya)) {
        circulo(cuerda, traste, { relleno: color.hueso, texto: color.palisandro, cuadrado: papel === "raiz", dice });
      } else if (papel === "pentatonica") {
        circulo(cuerda, traste, { relleno: color.palisandro, borde: color.hueso, texto: color.hueso, dice });
      } else if (papel) {
        g.fillStyle = color.hueso;
        g.beginPath();
        g.arc(geo.dedo(traste), geo.y(cuerda), geo.radio * 0.4, 0, 7);
        g.fill();
      }
      // poco antes del cambio, un aro avisa a qué notas conviene llegar
      if (anticipo > 0 && esDe(sigue, suya) && !esDe(ahora, suya)) {
        g.globalAlpha = anticipo;
        aro(g, geo, cuerda, traste, MASTIL.elegida);
        g.globalAlpha = 1;
      }
    }
  }
  const viene = tab.notas.find((n) => n.ini > t + 0.02 && n.ini < t + 1.5 && !suena(n));
  if (viene) aro(g, geo, viene.cuerda, viene.traste, MASTIL.suena);
  for (const nota of tab.notas.filter(suena)) {
    const dice = ahora.notas[nota.midi % 12];
    circulo(nota.cuerda, nota.traste, { relleno: MASTIL.suena, texto: MASTIL.sobreSuena, dice });
  }
}

function aro(g, geo, cuerda, traste, tono, abierto = 0) {
  g.strokeStyle = tono;
  g.lineWidth = 3;
  g.beginPath();
  g.arc(geo.dedo(traste), geo.y(cuerda), geo.radio + 2.5 + abierto, 0, 7);
  g.stroke();
}

function dibujarMadera(g, geo, cuerdas) {
  const { ancho, alto } = geo;
  const inicio = geo.desde === 0 ? geo.izquierda : 0;
  const [arriba, abajo] = [geo.y(cuerdas - 1), geo.y(0)];
  // vetas: líneas casi rectas, siempre las mismas
  g.strokeStyle = color.veta;
  g.lineWidth = 1.5;
  for (let i = 0; i < 9; i++) {
    const y = ((i + 0.5) / 9) * alto;
    g.beginPath();
    g.moveTo(inicio, y);
    g.bezierCurveTo(ancho * 0.3, y + 7 * Math.sin(i * 2.1), ancho * 0.65, y - 6 * Math.cos(i * 1.7), ancho, y + 4 * Math.sin(i));
    g.stroke();
  }
  g.textAlign = "center";
  for (let traste = geo.desde; traste <= geo.hasta; traste++) {
    const enOctava = traste > 0 && traste % 12 === 0;
    if (traste > geo.desde && (enOctava || [3, 5, 7, 9].includes(traste % 12))) {
      const [medio, centro] = [geo.dedo(traste), (arriba + abajo) / 2];
      g.fillStyle = color.hueso;
      g.globalAlpha = 0.38;
      for (const lado of enOctava ? [-1, 1] : [0]) {
        g.beginPath();
        g.arc(medio, centro + lado * geo.separacion, Math.min(6, geo.separacion * 0.3), 0, 7);
        g.fill();
      }
      g.globalAlpha = 0.9;
      g.font = letra(600, 13);
      g.fillText(traste, medio, alto - 7);
      g.globalAlpha = 1;
    }
    g.strokeStyle = traste === 0 ? color.hueso : color.traste;
    g.lineWidth = traste === 0 ? 6 : 2;
    linea(g, geo.x(traste), arriba - 7, geo.x(traste), abajo + 7);
  }
}

export function dibujarMelodia(canvas, tab, dur, { t, bucle }) {
  const { g, ancho, alto } = lienzo(canvas);
  const alturas = tab.notas.flatMap((n) => [n.midi, n.midi + n.bend]);
  const [grave, aguda] = [Math.min(...alturas, 60), Math.max(...alturas, 61)];
  const x = (segundos) => (segundos / dur) * ancho;
  const y = (midi) => alto - 9 - ((midi - grave) / Math.max(6, aguda - grave)) * (alto - 18);
  if (bucle) {
    g.fillStyle = color.elegido;
    g.fillRect(x(bucle.desde), 0, x(bucle.hasta - bucle.desde), alto);
    dibujarAsas(g, x(bucle.desde), x(bucle.hasta), alto);
  }
  g.strokeStyle = color.compas;
  g.lineWidth = 1;
  for (const uno of tab.pulso.unos) {
    const limite = Math.round(x(tab.pulso.beats[uno])) + 0.5;
    linea(g, limite, 0, limite, alto);
  }
  g.lineCap = "round";
  g.lineWidth = 2.6;
  for (const nota of tab.notas) {
    g.strokeStyle = suenaEn(nota, t) ? color.rojo : color.tinta;
    g.beginPath();
    g.moveTo(x(nota.ini), y(nota.midi));
    if (nota.bend > 0) for (const [segundos, semitonos] of nota.curva) g.lineTo(x(nota.ini + segundos), y(nota.midi + semitonos));
    else g.lineTo(Math.max(x(nota.ini) + 0.5, x(nota.fin) - 1.5), y(nota.midi));
    g.stroke();
  }
  g.lineCap = "butt";
  g.strokeStyle = color.rojo;
  g.lineWidth = 2;
  linea(g, x(t), 0, x(t), alto);
}

/** Las orillas de un rango, que se pueden agarrar para ajustarlo. */
function dibujarAsas(g, x1, x2, alto) {
  g.fillStyle = color.tinta;
  for (const x of [x1, x2]) {
    g.beginPath();
    g.roundRect(x - 2.5, alto * 0.25, 5, alto * 0.5, 2.5);
    g.fill();
  }
}

/** La canción entera: su melodía, los solos sugeridos y el tramo elegido. */
export function dibujarCancion(canvas, { contorno, solos, riffs }, dur, { tramo, riff, t }) {
  const { g, ancho, alto } = lienzo(canvas);
  const x = (segundos) => (segundos / dur) * ancho;
  const pie = alto > 90 ? 34 : 16; // en grande hay lugar para los tiempos
  for (const solo of solos) {
    g.fillStyle = color.elegido;
    g.globalAlpha = 0.35;
    g.fillRect(x(solo.desde), 0, x(solo.hasta - solo.desde), alto);
    g.globalAlpha = 1;
    g.fillStyle = color.rojo;
    g.fillRect(x(solo.desde), alto - 4, x(solo.hasta - solo.desde), 4);
  }
  riffs?.forEach(({ veces }, i) => veces.forEach(({ desde, hasta }) => {
    g.fillStyle = i === riff ? color.elegido : color.compas;
    g.globalAlpha = i === riff ? 1 : 0.45;
    g.fillRect(x(desde) + 1, 0, x(hasta - desde) - 1, alto); // la rendija separa una vez de la otra
    g.globalAlpha = 1;
  }));
  if (tramo) {
    g.fillStyle = color.elegido;
    g.fillRect(x(tramo.desde), 0, Math.max(2, x(tramo.hasta - tramo.desde)), alto);
    dibujarAsas(g, x(tramo.desde), x(tramo.hasta), alto);
  }
  const sonando = contorno.filter((m) => m !== null);
  const [grave, aguda] = [Math.min(...sonando, 45), Math.max(...sonando, 76)];
  g.strokeStyle = color.tinta;
  g.lineWidth = Math.max(2, Math.min(4, alto * 0.014));
  g.lineCap = "round";
  g.beginPath();
  contorno.forEach((midi, i) => {
    if (midi === null) return;
    const y = alto - pie - ((midi - grave) / (aguda - grave)) * (alto - pie - 10);
    const sigue = i > 0 && contorno[i - 1] !== null && Math.abs(contorno[i - 1] - midi) < 1.5;
    if (!sigue) g.moveTo(x(i / 10), y);
    g.lineTo(x((i + 0.7) / 10), y);
  });
  g.stroke();
  g.lineCap = "butt";
  g.textAlign = "left";
  g.font = letra(700, 13);
  g.fillStyle = color.tinta;
  // la letra va una vez por cada tanda seguida
  riffs?.forEach(({ veces }, i) => veces.forEach(({ desde, hasta }, k) => {
    if (k > 0 && desde - veces[k - 1].hasta < 0.2) return;
    if (x(hasta - desde) > 12) g.fillText(String.fromCharCode(65 + i), x(desde) + 5, 15);
  }));
  if (alto > 90) {
    g.font = letra(600, 13);
    g.fillStyle = color.tinta;
    const paso = [5, 10, 15, 30, 60, 120].find((p) => x(p) > 90) ?? 300;
    for (let s = paso; s < dur - paso / 3; s += paso) {
      g.textAlign = "center";
      g.fillText(reloj(s), x(s), alto - 12);
    }
  }
  if (t !== undefined) {
    g.strokeStyle = color.rojo;
    g.lineWidth = 2;
    linea(g, x(t), 0, x(t), alto);
  }
}

/** Las cuerdas del inicio. `impulsos[i]` es cuánto vibra cada una, de 0 a 1. */
export function dibujarCuerdas(canvas, impulsos, ahora) {
  const { g, ancho, alto } = lienzo(canvas);
  const desde = Math.max(480, ancho * 0.5); // no pasan por debajo del texto
  const hasta = ancho - 12; // llegan justo al borde punteado
  if (hasta - desde < 120) return;
  impulsos.forEach((impulso, i) => {
    const y = alturaDeCuerda(alto, i, impulsos.length);
    pincelDeCuerda(g, impulsos.length - 1 - i, impulsos.length);
    g.lineWidth *= 1.5;
    const velo = g.createLinearGradient(desde, 0, desde + 140, 0);
    velo.addColorStop(0, g.strokeStyle + "00");
    velo.addColorStop(1, g.strokeStyle);
    g.strokeStyle = velo;
    g.beginPath();
    for (let paso = 0; paso <= 80; paso++) {
      const onda = Math.sin((Math.PI * paso) / 80);
      g.lineTo(desde + ((hasta - desde) * paso) / 80, y + 9 * impulso * onda * Math.sin(ahora / (14 + 3 * i)));
    }
    g.stroke();
  });
}

export const alturaDeCuerda = (alto, i, total) => alto * (0.2 + (0.6 * i) / (total - 1));

/** El avance como una púa que recorre el mástil. Sin porcentaje, la púa va y viene. */
export function dibujarAvance(canvas, porcentaje, ahora, calmo) {
  const { g, ancho, alto } = lienzo(canvas);
  g.fillStyle = color.palisandro;
  g.beginPath();
  g.roundRect(0, 0, ancho, alto, 4);
  g.fill();
  const parte = porcentaje ?? (calmo ? 50 : 50 + 42 * Math.sin(ahora / 900));
  const [margen, cuerdas] = [22, 6];
  const x = (traste) => margen + (traste / 12) * (ancho - 2 * margen);
  const y = (i) => alto * (0.2 + (0.6 * i) / (cuerdas - 1));
  for (let traste = 0; traste <= 12; traste++) {
    g.strokeStyle = traste === 0 ? color.hueso : color.traste;
    g.lineWidth = traste === 0 ? 5 : 1.8;
    linea(g, x(traste), y(0) - 7, x(traste), y(5) + 7);
    if ([3, 5, 7, 9].includes(traste)) {
      g.fillStyle = color.hueso;
      g.globalAlpha = 0.4;
      g.beginPath();
      g.arc((x(traste - 1) + x(traste)) / 2, alto / 2, 4.5, 0, 7);
      g.fill();
      g.globalAlpha = 1;
    }
  }
  const pua = margen + (parte / 100) * (ancho - 2 * margen);
  for (let i = 0; i < cuerdas; i++) {
    pincelDeCuerda(g, cuerdas - 1 - i, cuerdas);
    g.strokeStyle = i < 3 ? MASTIL.lisa : MASTIL.entorchada;
    g.globalAlpha = 0.45;
    linea(g, margen, y(i), ancho - margen, y(i));
    g.globalAlpha = 1;
    if (porcentaje !== null) {
      g.strokeStyle = "#ef6a4e";
      g.lineWidth += 1;
      linea(g, margen, y(i), pua, y(i));
    }
  }
  g.fillStyle = MASTIL.suena;
  dibujarPua(g, pua, alto / 2 - 20, 44);
}

export const reloj = (segundos) => `${Math.floor(segundos / 60)}:${String(Math.floor(segundos % 60)).padStart(2, "0")}`;
