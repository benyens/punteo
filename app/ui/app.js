import { Reproductor } from "./audio.js";
import {
  acordeEn, alturaDeCuerda, conOctava, dibujarAvance, dibujarCancion, dibujarCuerdas, dibujarMastil, dibujarMelodia, dibujarTab,
  enSuAsa, leerColores, lugarEn, nombreDeNota, notaEn, puntoEn, reloj,
} from "./dibujo.js";
import { Parlante, notaSimple } from "./parlante.js";
import { Practica } from "./practica.js";

const { invoke, convertFileSrc } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const $ = (id) => document.getElementById(id);

const reproductor = new Reproductor();
const practica = new Practica(invoke, listen);
const parlante = new Parlante(invoke);
let cancion = null; // lo que devuelve `abrir`
let modo = "solo"; // o "riffs", o "improvisar", o "escalas", que no necesita canción
let solo = null; // la tab del solo, con los cambios aplicados
let riffs = null; // los de la guitarra, cada uno con su tab; null mientras no se busquen
let riff = 0; // cuál de ellos se practica
let tab = null; // la tab a la vista: la del solo o de un riff, o la de la canción entera con la frase que se improvisa
let elegida = null; // id de la nota que se está corrigiendo
let arrastrada = null; // cómo va quedando esa nota mientras se arrastra
let vacio = null; // { ini, cuerda } del lugar donde se va a poner una nota
let escrito = ""; // lo que se lleva escrito del traste
let acorde = null; // índice del acorde que se está corrigiendo
let pista = "cancion"; // qué se escucha, según pistas()
let metronomo = false;
let posicion = 0; // cuál de las posiciones de la escala muestra el mástil
let porSacar = null; // tramo marcado en la canción que todavía no se transcribe
let zoom = 150;
let avance = null; // porcentaje de la etapa en curso; null si no se puede saber

// ---------------------------------------------------------------- vistas y errores

function mostrar(vista) {
  $("ventana").dataset.vista = vista;
  $("error").hidden = $("aviso").hidden = true;
}

/** Corre algo que puede fallar; si falla, lo dice en la ventana. */
async function intentar(accion) {
  $("error").hidden = true;
  try {
    return await accion();
  } catch (error) {
    $("error").textContent = typeof error === "string" ? error : "Algo falló: " + error.message;
    $("error").hidden = false;
  }
}

let quitarAviso;
function avisar(texto) {
  clearTimeout(quitarAviso);
  $("aviso").textContent = texto;
  $("aviso").hidden = false;
  quitarAviso = setTimeout(() => ($("aviso").hidden = true), 5000);
}

/** Lo que se recuerda de una vez para otra en este computador. Sin memoria del navegador, se parte de nuevo. */
function guardado(que, siNo) {
  try {
    return JSON.parse(localStorage.getItem(que)) ?? siNo;
  } catch {
    return siNo;
  }
}

function recordar(que, valor) {
  try {
    localStorage.setItem(que, JSON.stringify(valor));
  } catch {} // no queda para la próxima, pero sirve ahora
}

/** Pone el texto solo si cambió, para no hacer trabajar a la ventana en cada cuadro. */
function escribir(elemento, texto) {
  if (elemento.textContent !== texto) elemento.textContent = texto;
}

async function irAlInicio() {
  practica.terminar();
  reproductor.pausar();
  soltar();
  cancion = solo = tab = null;
  mostrar("inicio");
  await listar();
}

async function listar() {
  const guardadas = (await intentar(() => invoke("guardadas"))) ?? [];
  $("anteriores").hidden = guardadas.length === 0;
  $("ocupan").textContent = `Ocupan ${espacio(guardadas.reduce((suma, g) => suma + g.peso, 0))}`;
  $("lista").replaceChildren(...guardadas.map(filaDe));
}

function filaDe(guardada) {
  const { id, titulo, afinacion, instrumento, tramo, improvisada, riffs } = guardada;
  const fila = document.createElement("li");
  const abrir = document.createElement("button");
  const detalle = document.createElement("span");
  const como = instrumento === "guitarra" ? sinNotas(afinacion) : INSTRUMENTOS[instrumento].nombre;
  const tiene = [tramo && `solo en ${reloj(tramo.desde)}`, riffs > 0 && plural(riffs, "riff"), !tramo && improvisada && "para improvisar"].filter(Boolean);
  detalle.textContent = tiene.length ? [como, ...tiene].join(", ") : "Falta elegir el solo";
  abrir.append(titulo, detalle);
  abrir.onclick = async () => {
    $("lista").inert = true; // una a la vez
    detalle.textContent = "Abriendo";
    const vista = await intentar(() => invoke("abrir_guardada", { id }));
    $("lista").inert = false;
    if (vista) abrirVista(vista);
    else fila.replaceWith(filaDe(guardada));
  };
  const borrar = document.createElement("button");
  borrar.title = "Borrar";
  borrar.setAttribute("aria-label", `Borrar ${titulo}`);
  borrar.innerHTML = '<svg><use href="#i-borrar"/></svg>';
  borrar.onclick = () => confirmarBorrado(fila, guardada);
  fila.append(abrir, borrar);
  return fila;
}

function confirmarBorrado(fila, guardada) {
  const pregunta = document.createElement("p");
  const cancelar = document.createElement("button");
  const borrar = document.createElement("button");
  pregunta.textContent = `¿Borrar «${guardada.titulo}» con su tab y tus correcciones? Libera ${espacio(guardada.peso)}.`;
  cancelar.textContent = "Cancelar";
  borrar.textContent = "Borrar";
  borrar.className = "principal";
  const volver = () => {
    const intacta = filaDe(guardada);
    fila.replaceWith(intacta);
    intacta.lastChild.focus();
  };
  cancelar.onclick = volver;
  fila.onkeydown = (e) => e.key === "Escape" && volver();
  borrar.onclick = async () => {
    await intentar(() => invoke("borrar_cancion", { id: guardada.id }));
    await listar();
  };
  fila.className = "confirmar";
  fila.replaceChildren(pregunta, cancelar, borrar);
  cancelar.focus();
}

function espacio(bytes) {
  const megas = Math.max(1, Math.round(bytes / 1e6));
  return megas < 1000 ? `${megas}\u00a0MB` : `${(megas / 1000).toLocaleString("es-CL", { maximumFractionDigits: 1 })}\u00a0GB`;
}

const PLURAL = { vez: "veces", "compás": "compases", riff: "riffs" };
const plural = (cuantos, que) => `${cuantos} ${cuantos === 1 ? que : PLURAL[que]}`;

/** "Medio tono abajo (Eb Ab Db Gb Bb Eb)" queda en "Medio tono abajo". */
const sinNotas = (afinacion) => afinacion.split(" (")[0];

// ---------------------------------------------------------------- instrumentos

const INSTRUMENTOS = {
  guitarra: { nombre: "Guitarra", baja: "Baja", sin: "Apagada", sola: "Sola" },
  // lo que no es bajo, batería, voz, piano ni guitarra: casi siempre un viento, pero puede ser un violín
  vientos: { nombre: "Vientos y otros", baja: "Bajos", sin: "Apagados", sola: "Solos" },
  piano: { nombre: "Piano", baja: "Bajo", sin: "Apagado", sola: "Solo" },
  voz: { nombre: "Voz", baja: "Baja", sin: "Apagada", sola: "Sola" },
};
const deQuien = () => (cancion.instrumento === "vientos" ? "vientos" : INSTRUMENTOS[cancion.instrumento].nombre.toLowerCase());
const parteActual = () => cancion.resumen.partes.find((p) => p.instrumento === cancion.instrumento);

function mostrarInstrumentos() {
  $("instrumento").replaceChildren(...cancion.resumen.partes.map(({ instrumento }) => new Option(INSTRUMENTOS[instrumento].nombre, instrumento)));
  $("instrumento").value = cancion.instrumento;
  $("instrumento").disabled = cancion.resumen.partes.length === 1;
  $("de-quien").textContent = cancion.instrumento === "vientos" ? "Vientos" : INSTRUMENTOS[cancion.instrumento].nombre;
  $("modo").querySelector("[data-modo=riffs]").hidden = cancion.instrumento !== "guitarra";
}

async function cambiarInstrumento(instrumento) {
  const improvisaba = modo === "improvisar";
  practica.terminar();
  reproductor.pausar();
  $("instrumento").disabled = true;
  const vista = await intentar(() => invoke("cambiar_instrumento", { instrumento }));
  if (!vista) return mostrarInstrumentos();
  abrirVista(vista);
  if (improvisaba) verImprovisar();
}

// ---------------------------------------------------------------- abrir

const ETAPAS = {
  leer: () => ["Leyendo la canción", ""],
  bajar: (p) => ["Bajando el separador", `Va en ${p}%. Pesa 188 MB y se baja solo esta vez.`],
  separar: (p) => ["Separando los instrumentos", `${p > 0 ? `Va en ${p}%${loQueQueda(p)}` : "Partiendo"}. Queda guardada: la próxima vez se abre al tiro.`],
  escuchar: () => ["Buscando la afinación y el pulso", "Unos segundos más."],
};
let inicioSeparacion = 0;

function loQueQueda(porcentaje) {
  const segundos = ((performance.now() - inicioSeparacion) / 1000) * (100 / porcentaje - 1);
  if (porcentaje < 8) return "";
  return segundos > 90 ? `, quedan unos ${Math.round(segundos / 60)} minutos` : `, quedan unos ${Math.max(5, Math.round(segundos / 5) * 5)} segundos`;
}

function alAvanzar({ etapa, porcentaje }) {
  if (etapa === "separar" && !porcentaje) inicioSeparacion = performance.now();
  const [titulo, detalle] = ETAPAS[etapa](porcentaje);
  $("etapa").textContent = titulo;
  $("detalle").textContent = detalle;
  avance = porcentaje;
  if (porcentaje === null) $("progreso").removeAttribute("aria-valuenow");
  else $("progreso").setAttribute("aria-valuenow", porcentaje);
  $("cancelar").hidden = etapa !== "separar";
  $("cancelar").disabled = false;
}

async function abrir(ruta) {
  reproductor.pausar();
  mostrar("espera");
  alAvanzar({ etapa: "leer", porcentaje: null });
  let vista = null;
  const fallo = await invoke("abrir", { ruta }).then((v) => void (vista = v), (error) => error);
  if (vista) return abrirVista(vista);
  await irAlInicio();
  if (fallo) intentar(() => Promise.reject(fallo));
}

function abrirVista(vista) {
  cancion = vista;
  solo = vista.tab;
  riffs = null;
  riff = 0;
  porSacar = null;
  $("titulo").textContent = $("titulo").title = vista.titulo;
  mostrarInstrumentos();
  mostrar("trabajo");
  verSolo();
  if (!solo && vista.con_riffs) verRiffs();
  else if (!solo && vista.improvisada) verImprovisar();
}

async function elegirArchivo() {
  const ruta = await window.__TAURI__.dialog.open({
    title: "Elige la canción",
    filters: [{ name: "Audio", extensions: ["mp3", "m4a", "flac", "wav", "ogg"] }],
  });
  if (ruta) abrir(ruta);
}

// ---------------------------------------------------------------- versiones

async function buscarVersion() {
  $("version").textContent = `Versión ${await window.__TAURI__.app.getVersion()}`;
  if (!(await invoke("version_nueva"))) return;
  $("version").textContent = "Hay una versión nueva";
  $("actualizar").hidden = false;
}

async function actualizar() {
  // mientras se baja no se empieza nada: la ventana se va a cerrar
  $("inicio").inert = true;
  $("actualizar").hidden = true;
  $("version").textContent = "Bajando la versión nueva";
  await intentar(() => invoke("actualizar_app"));
  // aquí se llega solo si falló
  $("inicio").inert = false;
  $("actualizar").hidden = false;
  $("version").textContent = "Hay una versión nueva";
}

function alActualizar({ payload: porcentaje }) {
  $("version").textContent = porcentaje < 100 ? `Bajando la versión nueva, va en ${porcentaje}%` : "Instalando. Punteo se vuelve a abrir solo.";
}

// ---------------------------------------------------------------- la tab

function ponerModo(nuevo) {
  practica.terminar();
  const conEscalas = [modo, nuevo].includes("escalas") && modo !== nuevo;
  modo = nuevo;
  if (conEscalas) cambiarDeTempo();
  soltar();
  porSacar = null;
  $("trabajo").dataset.modo = modo;
  for (const boton of $("modo").children) boton.setAttribute("aria-pressed", boton.dataset.modo === modo);
}

function verSolo() {
  ponerModo("solo");
  recibirTab(solo, true);
}

function recibirTab(nueva, otroTramo) {
  tab = nueva && { ...nueva, cuerdas: nueva.afinacion.cuerdas.map(nombreDeNota) };
  if (modo === "solo") solo = nueva;
  if (modo === "riffs" && nueva) riffs[riff].tab = nueva;
  if (tab && !tab.notas.some((n) => n.id === elegida)) elegida = null;
  if (vacio && !editable()) vacio = null;
  arrastrada = null;
  $("practica").hidden = !tab;
  // lo de otro instrumento sale en afinación estándar
  const deLaCancion = cancion.instrumento === "guitarra" || !conTramo() ? cancion.resumen.afinacion : { clave: "estandar" };
  const { afinacion, cents } = tab ?? { afinacion: deLaCancion, cents: cancion.resumen.cents };
  mostrarAfinacion(afinacion);
  $("afinacion").disabled = !tab;
  $("exportar").disabled = !tab?.notas.length;
  if (practica.activa) partirPractica(); // con las notas o la afinación nuevas
  explicarAfinacion(afinacion, cents);
  if (otroTramo) {
    if (tab) zoom = zoomComodo(tab.notas);
    // sin tab todavía, se puede escuchar la canción entera para encontrar el solo
    reproductor.abrir(tab?.tramo ?? { desde: 0, hasta: cancion.dur });
    ponerBucle(null);
    if (conTramo()) escuchar("cancion");
  } else if (pista === "tab") escuchar(hay("tab") ? "tab" : "cancion"); // con lo recién corregido
  mostrarEditor();
  mostrarAyuda();
}

function explicarAfinacion({ confianza, motivo }, cents) {
  const corrida = Math.abs(Math.round(cents));
  $("consejo").textContent =
    corrida >= 8 ? `Afina ${corrida} cents ${cents < 0 ? "abajo" : "arriba"}` : "";
  $("porque").hidden = !motivo;
  $("porque").textContent = confianza === "alta" ? "Cómo la supe" : "Por confirmar";
  $("motivo").firstElementChild.textContent = motivo && motivo[0].toUpperCase() + motivo.slice(1) + ".";
}

/** Que las notas rápidas de una misma cuerda no se monten. */
function zoomComodo(notas) {
  const ultima = {};
  const huecos = [];
  for (const { cuerda, ini } of notas) {
    if (cuerda in ultima) huecos.push(ini - ultima[cuerda]);
    ultima[cuerda] = ini;
  }
  huecos.sort((a, b) => a - b);
  return Math.max(150, Math.min(360, 31 / (huecos[Math.floor(huecos.length * 0.12)] || 0.2)));
}

/** Que se alcancen a ver los cuatro compases que vienen. */
function zoomDeAcordes() {
  const { desde, hasta } = compasesDesde(0, 4);
  return Math.max(60, Math.min(150, (0.7 * $("tab").clientWidth) / (hasta - desde)));
}

/** Si la tab es la de un tramo de la canción: el solo o un riff. */
const conTramo = () => modo === "solo" || modo === "riffs";
const cualRiff = () => (modo === "riffs" ? riff : null);
const pedirTab = (orden, argumentos) => intentar(async () => recibirTab(await invoke(orden, { riff: cualRiff(), ...argumentos }), false));
const cambiar = (cambio) => (conTramo() ? pedirTab("cambiar", { cambio }) : improvisar({ tipo: "ajustar", ajuste: cambio }));

async function deshacer() {
  if (!conTramo()) return improvisar({ tipo: "deshacer" });
  await pedirTab("deshacer");
  await ponerAlDia();
}

async function afinar(clave) {
  if (modo === "escalas") return estudiar({ afinacion: clave });
  if (!conTramo()) return improvisar({ tipo: "afinar", clave });
  await cambiar({ tipo: "afinar", clave });
  await ponerAlDia();
}

/** La afinación es una sola para todos los riffs: al cambiarla en uno, cambian los demás. */
async function ponerAlDia() {
  if (modo === "riffs") await intentar(async () => (riffs = await invoke("riffs")));
}

async function sacar(tramo) {
  practica.terminar();
  porSacar = null;
  soltar();
  reproductor.pausar();
  $("ayuda-cancion").hidden = false;
  $("ayuda-cancion").textContent = "Sacando las notas…";
  $("opciones").hidden = true;
  await intentar(async () => recibirTab(await invoke("transcribir", { tramo }), true));
  mostrarAyuda();
}

function mostrarAyuda() {
  if (modo === "riffs") return mostrarRiffs();
  if (modo !== "solo") {
    $("cancion").title = "Toca para ir a esa parte, arrastra para repetir un pedazo";
    $("ayuda-cancion").hidden = $("opciones").hidden = true;
    return;
  }
  const solos = parteActual().posibles_solos;
  const conTab = tab?.notas.length > 0;
  const saldriaMejor = Boolean(tab?.saldria_mejor && !porSacar);
  $("cancion").title = tab ? "Arrastra para sacar otro tramo" : "";
  $("ayuda-cancion").textContent = porSacar
    ? `De ${reloj(porSacar.desde)} a ${reloj(porSacar.hasta)}. ${tab?.cambios ? "Reemplaza la tab actual y tus correcciones." : "Ajusta las orillas si hace falta."}`
    : saldriaMejor
      ? "Punteo ahora distingue ligados y slides. Si sacas esta tab de nuevo, pierdes tus correcciones."
      : conTab
      ? ""
      : tab
        ? "No encontré notas en ese tramo. Arrastra para elegir otro."
        : [
            `No distinguí un solo claro de ${deQuien()}. Arrastra sobre la canción para marcar el tramo, o pasa a ${cancion.instrumento === "guitarra" ? "Riffs o a " : ""}Improvisar.`,
            `Encontré un solo de ${deQuien()}. Si buscabas otro, arrastra sobre la canción para marcarlo.`,
          ][solos.length] ?? `Encontré ${solos.length} solos de ${deQuien()}. Elige uno, o arrastra sobre la canción para marcar otro tramo.`;
  $("ayuda-cancion").hidden = !$("ayuda-cancion").textContent;
  $("opciones").hidden = Boolean(tab && !porSacar && !saldriaMejor);
  $("de-nuevo").hidden = $("conservar").hidden = !saldriaMejor;
  $("sacar").hidden = !porSacar;
  $("solos").hidden = Boolean(porSacar || saldriaMejor);
  $("oir").hidden = Boolean(tab);
  $("solos").replaceChildren(
    ...solos.map((solo) => {
      const boton = document.createElement("button");
      const cual = `de ${reloj(solo.desde)} a ${reloj(solo.hasta)}`;
      boton.textContent = solos.length === 1 ? `Sacar el solo ${cual}` : `Sacar ${cual}`;
      boton.classList.toggle("principal", solos.length === 1);
      boton.onclick = () => sacar(solo);
      return boton;
    }),
  );
}

// ---------------------------------------------------------------- riffs

const letraDe = (cual) => String.fromCharCode(65 + cual);

async function verRiffs() {
  const suya = cancion;
  ponerModo("riffs");
  if (!riffs) {
    recibirTab(null, true);
    const hallados = await intentar(() => invoke("riffs"));
    if (cancion !== suya) return;
    if (!hallados) return modo === "riffs" && verSolo();
    riffs = hallados;
    if (modo !== "riffs") return;
  }
  if (riffs.length) practicarRiff(riff);
  else mostrarAyuda();
}

function practicarRiff(cual) {
  const seguia = reproductor.sonando;
  practica.terminar();
  soltar();
  riff = cual;
  recibirTab(riffs[riff].tab, true);
  ponerBucle({ desde: 0, hasta: reproductor.dur });
  if (seguia) intentar(() => reproductor.tocar());
}

const cambiarDeRiff = (pasos) => riffs?.[riff + pasos] && practicarRiff(riff + pasos);

/** Un botón por riff. El mapa muestra dónde va cada uno. */
function mostrarRiffs() {
  $("cancion").title = riffs?.length ? "Toca un riff para practicarlo" : "";
  $("ayuda-cancion").textContent = !riffs
    ? "Buscando los riffs de la guitarra. Se hace una sola vez."
    : riffs.length ? "" : "No encontré pedazos de guitarra que se repitan en esta canción.";
  $("ayuda-cancion").hidden = !$("ayuda-cancion").textContent;
  $("opciones").hidden = !riffs?.length;
  $("solos").hidden = false;
  for (const id of ["sacar", "de-nuevo", "conservar", "oir"]) $(id).hidden = true;
  $("solos").replaceChildren(
    ...(riffs ?? []).map(({ veces, tab }, i) => {
      const boton = document.createElement("button");
      const [letra, cuantas] = [document.createElement("strong"), document.createElement("span")];
      letra.textContent = letraDe(i);
      cuantas.textContent = plural(veces.length, "vez");
      boton.append(letra, cuantas);
      boton.title = `${plural(tab.pulso.unos.length, "compás")}, desde ${reloj(veces[0].desde)}`;
      boton.setAttribute("aria-pressed", i === riff);
      boton.setAttribute("aria-label", `Riff ${letraDe(i)}, ${cuantas.textContent}`);
      boton.onclick = () => practicarRiff(i);
      return boton;
    }),
  );
}

// ---------------------------------------------------------------- improvisar

const CLASES = { mayor: "mayor", menor: "menor", quinta: "5", dominante: "7", menor7: "m7", mayor7: "maj7", semidisminuido: "m7b5" };
const MODOS = {
  pentatonicamenor: "pentatónica menor", pentatonicamayor: "pentatónica mayor", blues: "blues", menor: "menor", mayor: "mayor",
  dorico: "dórica", mixolidio: "mixolidia", frigio: "frigia", lidio: "lidia", locrio: "locria",
  menorarmonica: "menor armónica", menormelodica: "menor melódica", frigiodominante: "frigia dominante",
};
const doceNotas = () =>
  ["C", "C#/Db", "D", "D#/Eb", "E", "F", "F#/Gb", "G", "G#/Ab", "A", "A#/Bb", "B"].map((nombre, i) => new Option(nombre, i));
const opciones = (nombres) => Object.entries(nombres).map(([valor, nombre]) => new Option(nombre, valor));
$("raiz").append(...doceNotas());
$("tonica").append(...doceNotas());
$("clase").append(...opciones(CLASES));
$("modo-escala").append(...opciones(MODOS));

async function verImprovisar() {
  const t = (tab?.tramo.desde ?? 0) + reproductor.t;
  await intentar(async () => {
    const vista = await invoke("improvisar", { accion: { tipo: "abrir" } });
    ponerModo("improvisar");
    recibirImprovisacion(vista, true);
    // la posición de la frase que quedó a medias o, para partir, la más cercana a la mitad del mástil
    const lejos = ({ desde }) => Math.abs(desde - (tab.frase?.posicion.desde ?? 6));
    posicion = tab.posiciones.indexOf([...tab.posiciones].sort((a, b) => lejos(a) - lejos(b))[0]);
    mostrarCaja();
    ponerBucle(tab.frase?.tramo ?? null);
    reproductor.ir(tab.frase?.tramo.desde ?? t);
    escuchar(tab.frase ? "frase" : "sin");
  });
}

const improvisar = (accion) => intentar(async () => recibirImprovisacion(await invoke("improvisar", { accion }), false));

function recibirImprovisacion(vista, reciente) {
  const antes = tab;
  recibirTab(vista, reciente);
  // si la frase cambió mientras se escuchaba, sigue con la nueva
  if (!reciente && pista === "frase") escuchar(tab.frase ? "frase" : "sin");
  if (reciente || antes?.frase?.tramo.desde !== tab.frase?.tramo.desde) zoom = tab.frase ? zoomComodo(tab.notas) : zoomDeAcordes();
  posicion = Math.min(posicion, tab.posiciones.length - 1);
  mostrarPistas();
  mostrarCaja();
}

function mostrarCaja() {
  const { desde, hasta } = tab.posiciones[posicion];
  $("trastes").textContent = `Trastes ${desde} a ${hasta}`;
  $("bajar").disabled = posicion === 0;
  $("trepar").disabled = posicion === tab.posiciones.length - 1;
  if (modo === "escalas") return;
  $("tonica").value = tab.escala.tonica;
  $("modo-escala").value = tab.escala.modo;
}

function moverPosicion(pasos) {
  if (modo === "escalas") {
    const otra = tab.posiciones[posicion + pasos];
    return otra && estudiar({ desde: otra.desde });
  }
  posicion = Math.max(0, Math.min(tab.posiciones.length - 1, posicion + pasos));
  mostrarCaja();
}

function ponerEscala() {
  const escala = { tonica: Number($("tonica").value), modo: $("modo-escala").value };
  cambiar({ tipo: "escala", escala });
}

function ponerAcorde() {
  const [raiz, clase, en_toda] = [Number($("raiz").value), $("clase").value, $("en-toda").checked];
  const { desde, hasta } = tab.acordes[acorde];
  cambiar({ tipo: "acorde", t: (desde + hasta) / 2, raiz, clase, en_toda });
}

/** Una frase para lo que se está repitiendo o, si no, para los cuatro compases que vienen. */
async function pedirFrase() {
  const tramo = reproductor.bucle ?? compasesDesde(reproductor.t, 4);
  await improvisar({ tipo: "idear", tramo, posicion: tab.posiciones[posicion] });
  if (!tab.frase) return;
  soltar();
  mostrarEditor();
  ponerBucle(tab.frase.tramo);
  reproductor.ir(tab.frase.tramo.desde);
  await escuchar("frase");
  intentar(() => reproductor.tocar());
}

/** Lleva las orillas de un rango al compás más cercano, para que la vuelta caiga a tiempo. */
function aCompases({ desde, hasta }) {
  const orillas = [...iniciosDeCompas(), reproductor.dur];
  const cercana = (t) => orillas.reduce((mejor, _, i) => (Math.abs(orillas[i] - t) < Math.abs(orillas[mejor] - t) ? i : mejor), 0);
  const primera = Math.min(cercana(desde), orillas.length - 2);
  return { desde: orillas[primera], hasta: orillas[Math.max(primera + 1, cercana(hasta))] };
}

// ---------------------------------------------------------------- escalas

/** Qué tiene de particular cada una, para saber cuándo usarla. */
const SOBRE = {
  "escala:pentatonicamenor": "Cinco notas que casi no chocan con nada: la base del rock y del blues.",
  "escala:blues": "La pentatónica menor con la b5, que se toca de pasada.",
  "escala:pentatonicamayor": "La mayor sin las dos notas que chocan. Suena a country y a soul.",
  "escala:menor": "Oscura. De aquí sale casi todo el rock y el metal.",
  "escala:mayor": "La de do, re, mi. Las demás se entienden comparándolas con esta.",
  "escala:dorico": "Menor con la 6 mayor, así que suena menos triste. Mucho funk y jazz.",
  "escala:mixolidio": "Mayor con la b7. Calza con los acordes de séptima.",
  "escala:frigio": "Menor con la b2, pegada a la raíz. Suena a metal y a flamenco.",
  "escala:lidio": "Mayor con la #4. Suena flotante, a música de película.",
  "escala:locrio": "Con b2 y b5 nunca descansa. Calza con el acorde m7b5.",
  "escala:menorarmonica": "Menor con la 7 mayor, que empuja de vuelta a la raíz. Metal neoclásico.",
  "escala:menormelodica": "Menor con la 6 y la 7 mayores. Muy de jazz.",
  "escala:frigiodominante": "La b2 junto a una tercera mayor. Suena a flamenco y a música árabe.",
};
const ARPEGIOS = { mayor: "mayor", menor: "menor", dominante: "7", menor7: "m7", mayor7: "maj7", semidisminuido: "m7b5" };
const DIBUJOS = { subir: "Subir y bajar", terceras: "En terceras", tres: "De a tres", cuatro: "De a cuatro", memoria: "De memoria" };
const conPrefijo = (prefijo, nombres) => opciones(Object.fromEntries(Object.entries(nombres).map(([cual, nombre]) => [`${prefijo}:${cual}`, nombre])));
for (const [titulo, contenido] of [["Escalas", conPrefijo("escala", MODOS)], ["Arpegios", conPrefijo("arpegio", ARPEGIOS)]]) {
  const grupo = document.createElement("optgroup");
  grupo.label = titulo;
  grupo.append(...contenido);
  $("material").append(grupo);
}
$("dibujo").append(...opciones(DIBUJOS));

/** Lo que se está estudiando. `desde` es el traste donde parte la posición, para que al cambiar de escala la mano no salte. */
const estudio = {
  tonica: 9, material: "escala:pentatonicamenor", dibujo: "subir", desde: 4, afinacion: "estandar", ver: "nombre", tempo: 80,
  ...guardado("estudio", {}),
  semilla: Math.floor(Math.random() * 1e6),
};
const deMemoria = () => modo === "escalas" && estudio.dibujo === "memoria";

async function verEscalas() {
  const vista = await intentar(pedirEjercicio);
  if (!vista) return;
  cancion = { instrumento: "guitarra", resumen: { partes: [{ instrumento: "guitarra", posibles_solos: [], contorno: [] }] } };
  ponerModo("escalas");
  mostrar("trabajo");
  recibirEjercicio(vista);
}

function pedirEjercicio() {
  const [tipo, cual] = estudio.material.split(":");
  const { tonica, dibujo, desde, afinacion, semilla } = estudio;
  return invoke("estudiar", { pedido: { tonica, material: { [tipo]: cual }, dibujo, desde, afinacion, semilla } });
}

async function estudiar(cambios) {
  Object.assign(estudio, cambios);
  recordar("estudio", estudio);
  const vista = await intentar(pedirEjercicio);
  if (vista && modo === "escalas") recibirEjercicio(vista);
}

function recibirEjercicio(vista) {
  const seguia = reproductor.sonando;
  if (deMemoria()) for (const nota of vista.notas) nota.dice = vista.grados[nota.midi % 12].grado;
  recibirTab(vista, true);
  posicion = vista.posicion;
  mostrarCaja();
  $("tonica").value = estudio.tonica;
  $("material").value = estudio.material;
  $("dibujo").value = estudio.dibujo;
  for (const boton of $("ver").children) boton.setAttribute("aria-pressed", boton.dataset.ver === estudio.ver);
  const [tipo, cual] = estudio.material.split(":");
  const raiz = vista.grados[estudio.tonica].nombre;
  cancion.titulo = tipo === "escala" ? `${raiz} ${MODOS[cual]}` : `Arpegio de ${raiz}${{ mayor: "", menor: "m" }[cual] ?? ARPEGIOS[cual]}`;
  $("titulo").textContent = $("titulo").title = cancion.titulo;
  ponerBucle({ desde: 0, hasta: reproductor.dur });
  escuchar(pista === "fondo" ? "fondo" : "completo");
  if (seguia) intentar(() => reproductor.tocar());
}

/** Qué notas trae, desde la raíz, y qué tiene de particular. */
function presentar() {
  const notas = tab.grados.map((_, i) => tab.grados[(estudio.tonica + i) % 12]).filter(Boolean);
  const cuales = notas.map((nota) => nota[estudio.ver]).join(" ");
  if (deMemoria()) return "Busca cada grado en la cuerda que pide la tab. El mástil la muestra recién cuando suena.";
  return `${cuales}. ${SOBRE[estudio.material] ?? "Las notas del acorde, para caer bien cuando suena."}`;
}

const otrasNotas = () => estudiar({ semilla: estudio.semilla + 1 });

function verEnElMastil(que) {
  estudio.ver = que;
  recordar("estudio", estudio);
  for (const boton of $("ver").children) boton.setAttribute("aria-pressed", boton.dataset.ver === que);
  mostrarEditor();
}

// ---------------------------------------------------------------- afinación a mano

const A_MANO = "a-mano";
let octavas = 0;
let entendida = null; // la que se lleva escrita, si se entiende

function mostrarAfinacion({ clave, nombre }) {
  const selector = $("afinacion");
  if (![...selector.options].some((o) => o.value === clave)) selector.lastElementChild.before(new Option(nombre, clave));
  selector.value = clave;
}

function escribirAfinacion() {
  $("afinacion").value = tab.afinacion.clave;
  octavas = 0;
  $("escritas").value = "";
  entender();
  // al cerrarse, la lista se queda con el foco: hay que esperarla
  setTimeout(() => {
    $("escribir").showPopover();
    ubicar($("escribir"), $("afinacion"));
    $("escritas").focus();
  });
}

async function entender() {
  const texto = $("escritas").value;
  const leida = texto.trim() ? await invoke("leer_afinacion", { texto, octavas }).catch((error) => error) : "";
  if (texto !== $("escritas").value) return; // ya hay otra escrita
  entendida = leida.clave ? leida : null;
  for (const id of ["usar", "mas-grave", "mas-aguda"]) $(id).disabled = !entendida;
  const cuerdas = entendida && document.createElement("strong");
  if (cuerdas) cuerdas.textContent = entendida.cuerdas.map(conOctava).join("  ");
  $("entendidas").replaceChildren(...(cuerdas ? [cuerdas, ". En la estándar, la sexta es E2."] : [leida || "Por ejemplo D A D G B E, o con octavas, D2 A2 D3."]));
}

function usarAfinacion() {
  if (!entendida) return;
  const { clave, nombre } = entendida;
  $("escribir").hidePopover();
  const mias = guardado("afinaciones", []).filter((a) => a.clave !== clave);
  if (clave.startsWith(A_MANO)) recordar("afinaciones", [...mias, { clave, nombre }]);
  mostrarAfinacion(entendida);
  afinar(clave);
}

// ---------------------------------------------------------------- corregir

const TRASTES = 24;
const ORDINAL = (cuerda) => `${tab.cuerdas.length - cuerda}ª`;
const lugaresDe = (nota) =>
  tab.afinacion.cuerdas
    .map((aire, cuerda) => ({ cuerda, traste: nota.midi - aire }))
    .filter(({ traste }) => traste >= (nota.bend > 0 ? 1 : 0) && traste <= TRASTES)
    .reverse();

function enOtraOctava() {
  if (!tab?.octavas) return "";
  return `Va ${Math.abs(tab.octavas) === 1 ? "una octava" : "dos octavas"} más ${tab.octavas < 0 ? "abajo" : "arriba"} que la grabación, para que quepa en el mástil. `;
}

function mostrarEditor() {
  const nota = notaElegida();
  const frase = tab?.frase;
  // en las escalas se repite siempre, así que solo se avisa si es un pedazo
  const entero = ["escalas", "riffs"].includes(modo) && reproductor.bucle?.hasta - reproductor.bucle?.desde > reproductor.dur - 0.1;
  const repite = tab && !nota && !vacio && acorde === null && !entero && reproductor.bucle;
  $("oido").hidden = !practica.activa;
  $("practicar").hidden = !tab?.notas.length || Boolean(nota) || acorde !== null;
  $("ver-tono").hidden = $("practicar").hidden || cancion?.instrumento !== "guitarra";
  $("practicar").setAttribute("aria-pressed", practica.activa);
  $("idear").hidden = practica.activa;
  $("lugar").hidden = !nota || practica.activa;
  if (practica.activa) {
    for (const id of ["deshacer", "borrar", "quitar", "acorde", "no-repetir", "otras"]) $(id).hidden = true;
    escribir($("nota"), quePide());
    return;
  }
  $("otras").hidden = !deMemoria();
  $("deshacer").hidden = !tab?.cambios;
  $("borrar").hidden = !nota;
  $("no-repetir").hidden = !repite;
  $("quitar").hidden = !frase || Boolean(nota) || acorde !== null;
  $("idear").lastElementChild.textContent = frase ? "Otra frase" : "Dame una frase";
  $("idear").classList.toggle("principal", !frase);
  $("acorde").hidden = acorde === null;
  if (acorde !== null) {
    const { desde, raiz, clase } = tab.acordes[acorde];
    [$("raiz").value, $("clase").value] = [raiz, clase];
    $("nota").textContent = `Qué acorde suena en ${reloj(desde)}:`;
  }
  if (!nota) {
    if (vacio) $("nota").textContent = `Nota nueva en la ${ORDINAL(vacio.cuerda)} cuerda. Escribe el traste, o tócalo en el mástil.`;
    else if (acorde === null) {
      $("nota").textContent =
        modo === "escalas" ? tab ? presentar() : ""
        : repite && !frase ? `Repitiendo de ${reloj(tab.tramo.desde + repite.desde)} a ${reloj(tab.tramo.desde + repite.hasta)}.`
        : conTramo() ? `${enOtraOctava()}Toca una nota para corregirla, o una cuerda para agregar otra.${tab?.octavas ? "" : " Con puntos debajo, las menos seguras."}`
        : frase ? "Toca una nota, un acorde o una cuerda para corregir la frase."
        : "Improvisa con las notas del mástil, o pide una frase para partir. Si un acorde no es, tócalo.";
    }
    return;
  }
  $("nota").textContent = `Es un ${nombreDeNota(nota.midi)}. Arrástralo, o alárgalo de su orilla.`;
  $("traste").textContent = nota.traste;
  $("traste-menos").disabled = nota.traste === 0;
  $("traste-mas").disabled = nota.traste === TRASTES;
  $("lugares").replaceChildren(
    ...lugaresDe(nota).map(({ cuerda, traste }) => {
      const boton = document.createElement("button");
      boton.textContent = ORDINAL(cuerda);
      boton.title = traste === 0 ? "Al aire" : `Traste ${traste}`;
      boton.setAttribute("aria-label", `${ORDINAL(cuerda)} cuerda, ${boton.title.toLowerCase()}`);
      boton.setAttribute("aria-pressed", cuerda === nota.cuerda);
      boton.onclick = () => cuerda !== nota.cuerda && cambiar({ tipo: "mover", nota: nota.id, cuerda });
      return boton;
    }),
  );
}

const notaElegida = () => tab?.notas.find((n) => n.id === elegida);

/** Deja de corregir lo que se estaba corrigiendo. */
function soltar() {
  clearTimeout(alEscribir);
  elegida = arrastrada = vacio = acorde = null;
  escrito = "";
}

function elegir(nota) {
  soltar();
  if (nota) {
    reproductor.pausar(); // el mástil pasa a mostrar dónde se puede tocar
    oir(nota);
  }
  elegida = nota?.id ?? null;
  mostrarEditor();
}

/** Hace sonar una nota sola, afinada con la grabación. Si no se puede, no es para interrumpir. */
const oir = (nota) => parlante.tocar(nota, tab.cents).catch(() => {});

/** La nota anterior o la siguiente a la elegida. */
function elegirVecina(pasos) {
  const nota = tab.notas[tab.notas.findIndex((n) => n.id === elegida) + pasos];
  if (!nota) return;
  elegir(nota);
  reproductor.ir(nota.ini);
}

function elegirAcorde(indice) {
  const otro = indice !== acorde;
  soltar();
  acorde = otro ? indice : null;
  if (acorde !== null) {
    reproductor.pausar();
    reproductor.ir(tab.acordes[acorde].desde + 0.02); // y el mástil muestra sus notas
  }
  mostrarEditor();
}

/** Lo que se corrige en el mástil, mientras la canción está detenida: una nota y sus lugares, o la cuerda donde falta una. */
function eleccion() {
  if (reproductor.sonando) return null;
  if (vacio) return { cuerda: vacio.cuerda };
  const nota = arrastrada ?? notaElegida();
  return nota && { nota, lugares: lugaresDe(nota) };
}

/** Entre qué segundos se pueden poner notas: en todo el solo o el riff o, al improvisar, en la frase. */
const editable = () => (conTramo() ? { desde: 0, hasta: reproductor.dur } : tab.frase?.tramo);

const cuartosDeBeat = () =>
  tab.pulso.beats.flatMap((beat, i, beats) => [0, 0.25, 0.5, 0.75].map((parte) => beat + parte * ((beats[i + 1] ?? beat) - beat)));

/** El momento, atraído por el de otra nota o por un cuarto de beat si hay uno al lado. */
function calzar(t, salvo) {
  const masCerca = (momentos) => momentos.reduce((a, b) => (Math.abs(b - t) < Math.abs(a - t) ? b : a), Infinity);
  const iman = 7 / zoom;
  const otra = masCerca(tab.notas.filter((n) => n.id !== salvo).map((n) => n.ini));
  const cual = Math.abs(otra - t) < iman ? otra : masCerca(cuartosDeBeat());
  return Math.abs(cual - t) < iman ? cual : t;
}

function ponerVacio(segundo, cuerda) {
  const limites = editable();
  // tocar de nuevo el mismo lugar lo suelta
  const mismo = vacio?.cuerda === cuerda && Math.abs(vacio.ini - segundo) < 14 / zoom;
  soltar();
  if (limites && !mismo && segundo >= limites.desde && segundo < limites.hasta - 0.05) {
    reproductor.pausar();
    vacio = { ini: Math.max(limites.desde, calzar(segundo)), cuerda };
  }
  mostrarEditor();
}

/** Sin mouse: el lugar parte donde va la canción, en la cuerda de la nota más cercana, y se mueve con las flechas. */
function agregarAqui() {
  const t = reproductor.t;
  const cerca = tab.notas.reduce((a, b) => (Math.abs(b.ini - t) < Math.abs((a?.ini ?? Infinity) - t) ? b : a), null);
  ponerVacio(t, cerca?.cuerda ?? 2);
}

function moverVacio(pasos, cuerdas) {
  const { desde, hasta } = editable();
  const { ini, cuerda } = vacio;
  const cuartos = cuartosDeBeat().filter((q) => q >= desde && q < hasta - 0.05);
  const siguiente = pasos > 0 ? cuartos.find((q) => q > ini + 0.005) : cuartos.findLast((q) => q < ini - 0.005);
  vacio = { ini: pasos ? (siguiente ?? ini) : ini, cuerda: Math.max(0, Math.min(tab.cuerdas.length - 1, cuerda + cuerdas)) };
  if (pasos) reproductor.ir(vacio.ini);
  mostrarEditor();
}

/** Los segundos que entiende el motor: al improvisar parten con la frase. */
const enSuTramo = (cambio) => {
  const { desde } = editable();
  return cambiar({ ...cambio, ini: cambio.ini - desde, fin: cambio.fin - desde });
};

async function agregar(cuerda, traste) {
  const { ini } = vacio;
  const antes = new Set(tab.notas.map((n) => n.id));
  // hasta la nota que sigue, sin pasar de medio segundo
  const sigue = tab.notas.find((n) => n.ini > ini + 0.04)?.ini ?? Infinity;
  const fin = Math.max(ini + 0.08, Math.min(sigue, ini + 0.5, editable().hasta));
  soltar();
  await enSuTramo({ tipo: "poner", ini, fin, cuerda, traste });
  elegir(tab.notas.find((n) => !antes.has(n.id)));
}

/** Un traste para la nota elegida, o para la que se está poniendo. */
async function pisar(cuerda, traste) {
  clearTimeout(alEscribir);
  escrito = "";
  if (vacio) return agregar(cuerda, traste);
  const nota = notaElegida();
  if (!nota || (nota.cuerda === cuerda && nota.traste === traste)) return;
  await cambiar({ tipo: "pisar", nota: nota.id, cuerda, traste });
  if (notaElegida()?.id === nota.id) oir(notaElegida());
}

let alEscribir;
function ponerEscrito() {
  const donde = vacio ?? notaElegida();
  if (donde) pisar(donde.cuerda, Number(escrito));
  else escrito = "";
}

function escribirTraste(digito) {
  clearTimeout(alEscribir);
  escrito = Number(escrito + digito) <= TRASTES ? escrito + digito : digito;
  // 1 y 2 pueden ser el comienzo de 10 a 24
  if (escrito === "1" || escrito === "2") alEscribir = setTimeout(ponerEscrito, 800);
  else ponerEscrito();
}

function moverElegida(sentido) {
  const nota = notaElegida();
  const lugares = lugaresDe(nota);
  const destino = lugares[lugares.findIndex((l) => l.cuerda === nota.cuerda) - sentido];
  if (destino) cambiar({ tipo: "mover", nota: nota.id, cuerda: destino.cuerda });
}

function borrarElegida() {
  cambiar({ tipo: "borrar", nota: elegida });
}

async function exportar() {
  const ruta = await window.__TAURI__.dialog.save({
    title: "Exportar la tab",
    defaultPath: `${cancion.titulo}${{ improvisar: ", frase", riffs: `, riff ${letraDe(riff)}` }[modo] ?? ""}.gp5`,
    filters: [
      { name: "Guitar Pro", extensions: ["gp5"] },
      { name: "MIDI", extensions: ["mid"] },
      { name: "Texto", extensions: ["txt"] },
    ],
  });
  if (!ruta) return;
  await intentar(async () => {
    await invoke("exportar_a", { hoja: modo, riff: cualRiff(), ruta });
    avisar(`Tab guardada en ${ruta.split(/[\\/]/).pop()}`);
  });
}

// ---------------------------------------------------------------- tono

const PERILLAS = [["ganancia", "Ganancia"], ["bajos", "Bajos"], ["medios", "Medios"], ["agudos", "Agudos"], ["reverb", "Reverb"]];
const CANALES = [
  [2, "Canal limpio"],
  [4, "Crunch suave: satura solo si tocas fuerte"],
  [6.5, "Crunch: satura parejo"],
  [8.5, "Lead: mucha ganancia"],
  [Infinity, "Lead a fondo: ganancia de metal"],
];
const conComa = (valor) => valor.toLocaleString("es-CL", { maximumFractionDigits: 1 });
let tonoDe = null; // de qué tab es el tono que se está mostrando

/** El número 0 queda abajo a la izquierda y el 10 abajo a la derecha, como en un ampli. */
function perilla(nombre, { valor, margen }) {
  const punto = (cuanto, radio) => {
    const angulo = ((cuanto - 5) * 28 * Math.PI) / 180;
    return [50 + radio * Math.sin(angulo), 50 - radio * Math.cos(angulo)].map((v) => v.toFixed(1));
  };
  const [desde, hasta] = [Math.max(0, valor - margen), Math.min(10, valor + margen)];
  const largo = (hasta - desde) * 28 > 180 ? 1 : 0;
  const numeros = Array.from({ length: 11 }, (_, n) => {
    const [x, y] = punto(n, 43);
    return `<text x="${x}" y="${y}">${n}</text>`;
  });
  const cuadro = document.createElement("figure");
  cuadro.innerHTML = `<svg viewBox="0 0 100 92" aria-hidden="true">
    <path class="margen" d="M${punto(desde, 32)} A32 32 0 ${largo} 1 ${punto(hasta, 32)}"/>${numeros.join("")}
    <circle class="falda" cx="50" cy="50" r="27"/><circle class="tapa" cx="50" cy="50" r="17"/>
    <path class="marca" d="M${punto(valor, 6)} L${punto(valor, 23)}"/></svg>
    <figcaption><strong>${conComa(valor)}</strong>${nombre}</figcaption>`;
  return cuadro;
}

function decirDelay(delay) {
  if (!delay) return "Delay: no se oye uno claro.";
  const { ms, mezcla, figura } = delay;
  return `Delay: ${ms} ms${figura ? `, ${figura}` : ""}, con la mezcla en ${mezcla}% o algo más.`;
}

async function verTono() {
  if (tonoDe === tab) return;
  const suya = tab;
  $("canal").textContent = "Escuchando la guitarra…";
  $("perillas").replaceChildren();
  const tono = await intentar(() => invoke("tono", { riff: cualRiff() }));
  if (tab !== suya || !$("tono").matches(":popover-open")) return;
  if (tono === undefined) return $("tono").hidePopover();
  tonoDe = tab;
  $("canal").textContent = tono ? CANALES.find(([tope]) => tono.ganancia.valor < tope)[1] : "Es muy corto para sacarle el tono";
  if (tono) {
    $("perillas").replaceChildren(...PERILLAS.map(([cual, nombre]) => perilla(nombre, tono[cual])));
    $("eco").textContent = decirDelay(tono.delay);
  }
  ubicar($("tono"), $("ver-tono"));
}

// ---------------------------------------------------------------- nota a nota

const INTERFAZ = /focusrite|scarlett|audient|motu|presonus|behringer|umc|steinberg|universal audio|interface|usb audio/i;
let sinOir = null; // cuándo se empezó a escuchar, mientras no haya llegado ningún sonido
let vuelve = null; // el paso al que se vuelve después de escuchar la canción
let destello = null; // { notas, desde } de lo recién acertado
let rehacer; // espera a que se termine de arrastrar lo que se repite

function quePide() {
  if (sinOir && performance.now() - sinOir > 6000) return "Todavía no llega sonido. Revisa el cable, la ganancia y la entrada elegida.";
  const { notas } = practica.paso;
  const [{ cuerda, traste, bend, dice }] = notas;
  const estira = { 0.5: "un cuarto de tono", 1: "medio tono", 2: "un tono", 3: "un tono y medio", 4: "dos tonos" }[bend];
  const pide = dice
    ? `Toca la ${dice === "1" ? "raíz" : dice} en la ${ORDINAL(cuerda)} cuerda.`
    : notas.length > 1
    ? `Toca juntas ${notas.map((n) => `${ORDINAL(n.cuerda)} en ${n.traste}`).join(", ")}.`
    : `Toca la ${ORDINAL(cuerda)} cuerda, ${traste === 0 ? "al aire" : `traste ${traste}`}${estira ? `, y estírala ${estira}` : ""}.`;
  return practica.otra === null ? pide : `Sonó ${nombreDeNota(practica.otra)}. ${pide}`;
}

async function alternarPractica() {
  if (practica.activa) return practica.terminar();
  reproductor.pausar();
  soltar();
  await intentar(async () => {
    const entradas = await invoke("entradas");
    let guardada = null;
    try {
      guardada = localStorage.getItem("entrada");
    } catch {} // sin memoria del navegador, se elige de nuevo
    const cual =
      entradas.find((e) => e.id === guardada) ??
      entradas.find((e) => INTERFAZ.test(e.nombre)) ??
      entradas.find((e) => e.principal) ??
      entradas[0];
    if (!cual) throw "Este computador no tiene una entrada de audio.";
    practica.entrada = cual.id;
    $("entrada").replaceChildren(...entradas.map((e) => new Option(e.nombre, e.id, false, e.id === cual.id)));
    await partirPractica();
  });
}

/** Desde donde va la canción, con lo que se está repitiendo o con todo. */
async function partirPractica() {
  const { desde, hasta } = reproductor.bucle ?? { desde: 0, hasta: Infinity };
  const notas = tab.notas.filter((n) => n.ini > desde - 0.03 && n.ini < hasta - 0.03);
  if (notas.length === 0) return practica.terminar();
  if (!practica.activa) sinOir = performance.now();
  await intentar(async () => {
    try {
      await practica.empezar(notas, reproductor.t);
    } catch (error) {
      practica.terminar();
      throw error;
    }
  });
}

/** Moverse por la canción; esperando notas, a la primera desde ahí. */
const irA = (t) => (practica.activa && !reproductor.sonando ? practica.irA(t) : reproductor.ir(t));

practica.alCambiar = () => {
  if (practica.activa) reproductor.ir(practica.paso.ini);
  mostrarEditor();
};
practica.alAcertar = ({ notas }) => (destello = { notas, desde: performance.now() });
practica.alCompletar = (costaron) =>
  avisar(costaron === 0 ? "Vuelta completa, sin errores." : `Vuelta completa. Te ${costaron === 1 ? "costó 1 nota" : `costaron ${costaron} notas`}.`);
practica.alCortarse = () => {
  mostrarEditor();
  intentar(() => Promise.reject("Se cortó la entrada de audio. Revisa el cable y vuelve a partir."));
};

function mostrarNivel() {
  const parte = Math.max(0, Math.min(1, (20 * Math.log10(practica.nivel + 1e-6) + 60) / 54));
  $("nivel").style.setProperty("--parte", parte.toFixed(2));
  $("nivel").setAttribute("aria-valuenow", Math.round(parte * 100));
  if (parte > 0.05) sinOir = null;
  escribir($("nota"), quePide());
}

// ---------------------------------------------------------------- tocar

const iniciosDeCompas = () => tab.pulso.unos.map((i) => Math.max(0, tab.pulso.beats[i])).filter((t) => t < reproductor.dur);
const compasEn = (t) => iniciosDeCompas().findLastIndex((inicio) => inicio <= t + 0.03);

const alternar = () => (reproductor.sonando ? reproductor.pausar() : intentar(() => reproductor.tocar()));

function compasAtras() {
  const compases = iniciosDeCompas();
  const actual = Math.max(0, compasEn(reproductor.t));
  irA(reproductor.t - compases[actual] > 0.6 ? compases[actual] : compases[Math.max(0, actual - 1)]);
}

function ponerBucle(bucle) {
  reproductor.bucle = bucle;
  $("repetir").setAttribute("aria-pressed", Boolean(bucle));
  $("subir").disabled = !bucle;
  mostrarEditor();
  clearTimeout(rehacer);
  if (practica.activa) rehacer = setTimeout(partirPractica, 120);
}

function compasesDesde(t, cuantos) {
  const compases = iniciosDeCompas();
  const actual = Math.max(0, compasEn(t));
  return { desde: compases[actual], hasta: compases[actual + cuantos] ?? reproductor.dur };
}

function repetir() {
  if (reproductor.bucle) return ponerBucle(null);
  ponerBucle(compasesDesde(reproductor.t, conTramo() ? 1 : 4));
  reproductor.ir(reproductor.bucle.desde);
}

/** Lo que se puede escuchar, y cómo se llama cada cosa. */
function pistas() {
  const { baja, sin, sola } = INSTRUMENTOS[cancion.instrumento];
  if (modo === "escalas") return { completo: "Con el ejercicio", fondo: "Solo los acordes" };
  return conTramo()
    ? { cancion: "Normal", baja, sin, sola, tab: "Tab" }
    : { cancion: "Canción", sin: `Sin ${deQuien()}`, frase: "Con la frase" };
}

const hay = (cual) => (cual === "frase" ? Boolean(tab.frase) : cual !== "tab" || tab?.notas.length > 0);
const archivoDe = (cual) => (modo === "escalas" ? tab[cual] : cual === "frase" ? tab.frase.audio : cual === "tab" ? invoke("tocar_tab", { riff: cualRiff() }) : cancion[cual]);
let pedidas = 0;

async function escuchar(cual) {
  pista = cual;
  const esta = ++pedidas;
  mostrarPistas();
  await intentar(async () => {
    try {
      const archivo = await archivoDe(cual);
      const suena = metronomo ? await invoke("con_metronomo", { pista: archivo }) : archivo;
      if (esta === pedidas) reproductor.ponerFuente(convertFileSrc(suena));
    } catch (error) {
      // si mientras tanto se eligió otra cosa, esta ya no importa
      if (esta === pedidas) throw error;
    }
  });
}

function alternarMetronomo() {
  metronomo = !metronomo;
  $("metronomo").setAttribute("aria-pressed", metronomo);
  escuchar(pista);
}

function siguientePista() {
  const cuales = Object.keys(pistas()).filter(hay);
  escuchar(cuales[(cuales.indexOf(pista) + 1) % cuales.length]);
}

function mostrarPistas() {
  $("pistas").replaceChildren(
    ...Object.entries(pistas()).map(([cual, nombre]) => {
      const boton = document.createElement("button");
      boton.textContent = nombre;
      boton.disabled = !hay(cual);
      if (cual === "tab") boton.title = "Una guitarra toca lo que dice la tab, en lugar de la grabación";
      boton.setAttribute("aria-pressed", cual === pista);
      boton.onclick = () => escuchar(cual);
      return boton;
    }),
  );
}

/** De todo lo que suena, y se recuerda para la próxima vez. */
function ponerVolumen(pedido) {
  const valor = Math.max(0, Math.min(100, pedido));
  $("nivel-general").value = valor;
  $("cuanto").textContent = `${valor}%`;
  $("ver-volumen").title = `Volumen: ${valor}% (− y +)`;
  $("ver-volumen").setAttribute("aria-label", `Volumen: ${valor}%`);
  $("ver-volumen").querySelector("use").setAttribute("href", valor === 0 ? "#i-mudo" : valor < 50 ? "#i-volumen-bajo" : "#i-volumen");
  // al cuadrado, porque al oído la mitad de la onda no le suena a la mitad
  reproductor.volumen = parlante.volumen = (valor / 100) ** 2;
  recordar("volumen", valor);
}

function moverVolumen(cuanto) {
  ponerVolumen(Number($("nivel-general").value) + cuanto);
  if (!$("volumen").matches(":popover-open")) avisar(`Volumen: ${$("cuanto").textContent}`);
}

/** En una canción, el porcentaje de la original. Los ejercicios están escritos a 100 bpm, así que ahí es el tempo. */
function ponerVelocidad(pedida) {
  const { min, max } = $("velocidad");
  const valor = Math.max(min, Math.min(max, pedida));
  $("velocidad").value = valor;
  $("porciento").textContent = modo === "escalas" ? `${valor} bpm` : `${valor}%`;
  reproductor.velocidad(valor);
  if (modo === "escalas") recordar("estudio", Object.assign(estudio, { tempo: valor }));
}

/** Al entrar a las escalas, o al salir de ellas. */
function cambiarDeTempo() {
  const enEscalas = modo === "escalas";
  Object.assign($("velocidad"), enEscalas ? { min: 40, max: 200 } : { min: 25, max: 110 });
  ponerVelocidad(enEscalas ? estudio.tempo : 100);
  $("subir").title = enEscalas ? "Cada vez que se repite, sube 5 bpm" : "Cada vez que se repite, sube la velocidad 5% hasta llegar a 100%";
  metronomo = enEscalas;
  $("metronomo").setAttribute("aria-pressed", metronomo);
}

const presionado = (id) => $(id).getAttribute("aria-pressed") === "true";
reproductor.alCambiar = () => {
  const accion = reproductor.sonando ? "Pausar" : "Tocar";
  for (const id of ["tocar", "oir"]) $(id).querySelector("use").setAttribute("href", reproductor.sonando ? "#i-pausa" : "#i-tocar");
  $("oir").lastElementChild.textContent = reproductor.sonando ? "Pausar" : "Escuchar";
  $("tocar").setAttribute("aria-label", accion);
  $("tocar").title = `${accion} (espacio)`;
  if (reproductor.sonando && vacio) elegir(null);
  if (!practica.activa) return;
  if (reproductor.sonando) {
    // se escucha cómo va, y al pausar se vuelve a la nota en que se estaba
    vuelve = practica.actual;
    practica.callar();
  } else if (vuelve !== null) {
    practica.ir(vuelve);
    vuelve = null;
  }
};
reproductor.alDarLaVuelta = () => {
  const velocidad = Number($("velocidad").value);
  if (presionado("subir") && velocidad < (modo === "escalas" ? $("velocidad").max : 100)) ponerVelocidad(velocidad + 5);
};

// ---------------------------------------------------------------- dibujar

const calmo = matchMedia("(prefers-reduced-motion: reduce)");
const oscuro = matchMedia("(prefers-color-scheme: dark)");
const impulsos = [0, 0, 0, 0, 0, 0]; // cuánto vibra cada cuerda del inicio, de la primera a la sexta
let mostrado = 0; // el avance dibujado persigue al real para no saltar
let ultimo = []; // de qué estaba hecho el último cuadro
let tVista = 0; // al practicar, la tab se desliza de una nota a la otra

function cuadro(ahora) {
  requestAnimationFrame(cuadro);
  const { vista } = $("ventana").dataset;
  const real = reproductor.t;
  const desliza = practica.activa && !reproductor.sonando && !calmo.matches && Math.abs(real - tVista) > 0.002;
  const t = (tVista = desliza ? tVista + (real - tVista) * 0.3 : real);
  if (practica.activa) mostrarNivel();
  const abierto = destello && Math.max(0, (ahora - destello.desde) / 320);
  if (abierto >= 1) destello = null;
  // detenida, la ventana no gasta: solo se dibuja si algo cambió
  const quieto = vista === "trabajo" ? !reproductor.sonando && !destello : vista === "inicio" && impulsos.every((i) => i === 0);
  const estado = [vista, t, zoom, elegida, arrastrada, vacio, escrito, acorde, posicion, estudio.ver, tab, destello, practica.activa, practica.actual, porSacar, riffs, riff, modo, reproductor.bucle, oscuro.matches, document.fonts.status];
  estado.push(...["tab", "cancion", "cuerdas"].flatMap((id) => [$(id).clientWidth, $(id).clientHeight]), devicePixelRatio);
  if (quieto && estado.every((valor, i) => valor === ultimo[i])) return;
  ultimo = estado;

  if (vista === "inicio") {
    dibujarCuerdas($("cuerdas"), impulsos, ahora);
    impulsos.forEach((impulso, i) => (impulsos[i] = impulso < 0.02 ? 0 : impulso * 0.965));
  } else if (vista === "espera") {
    mostrado = avance === null || avance < mostrado ? (avance ?? 0) : mostrado + (avance - mostrado) * 0.08;
    dibujarAvance($("progreso"), avance === null ? null : mostrado, ahora, calmo.matches);
  } else {
    const { sonando, bucle } = reproductor;
    const { contorno, posibles_solos } = parteActual();
    if (modo !== "escalas") dibujarCancion($("cancion"), { contorno, solos: modo === "solo" ? posibles_solos : [], riffs: modo === "riffs" ? riffs : null }, cancion.dur, {
      tramo: tramoALaVista(),
      riff,
      t: (tab?.tramo.desde ?? 0) + t,
    });
    if (!tab) return;
    const esperadas = practica.activa && !sonando ? practica.paso.notas.map((n) => n.id) : null;
    dibujarTab($("tab"), conLaArrastrada(), { t, zoom, bucle, elegida, vacio, escrito, acorde, sonando, vibrar: sonando && !calmo.matches, esperadas });
    dibujarMastil($("mastil"), tab, t, {
      eleccion: eleccion(),
      posicion: conTramo() ? null : tab.posiciones[posicion],
      bucle,
      esperadas,
      destello: destello && !calmo.matches && { notas: destello.notas, avance: abierto },
      ver: estudio.ver,
      deMemoria: deMemoria(),
    });
    if (conTramo()) dibujarMelodia($("melodia"), tab, reproductor.dur, { t, bucle });
    escribir($("posicion").firstElementChild, `Compás ${Math.max(0, compasEn(t)) + 1} de ${iniciosDeCompas().length}`);
    const suena = modo === "escalas" && tab.acordes.find((a) => t < a.hasta - 0.02);
    escribir($("posicion").lastElementChild, suena ? `Suena ${suena.nombre}` : `${reloj(tab.tramo.desde + t)} de la canción`);
  }
}

// ---------------------------------------------------------------- ratón y teclado

/** Arrastrar sobre una franja elige un rango, y agarrar una de sus orillas lo ajusta. Tocarla sin mover avisa el punto. */
function elegirRango(canvas, { dur, elegido, alArrastrar, alSoltar, alTocar }) {
  let origen = null;
  const segundo = (e) => {
    const { left, width } = canvas.getBoundingClientRect();
    return Math.max(0, Math.min(dur(), ((e.clientX - left) / width) * dur()));
  };
  /** Si el puntero está sobre una orilla, el segundo de la orilla contraria. */
  const contraria = (e) => {
    const [rango, margen] = [elegido(), (9 / canvas.clientWidth) * dur()];
    if (!rango) return undefined;
    if (Math.abs(segundo(e) - rango.desde) < margen) return rango.hasta;
    if (Math.abs(segundo(e) - rango.hasta) < margen) return rango.desde;
  };
  const rango = (e) => {
    const [a, b] = [origen.t, segundo(e)].sort((x, y) => x - y);
    return { desde: a, hasta: b };
  };
  canvas.onpointerdown = (e) => {
    origen = { x: e.clientX, t: contraria(e) ?? segundo(e), movido: false };
    canvas.setPointerCapture(e.pointerId);
  };
  canvas.onpointermove = (e) => {
    if (!origen) return void (canvas.style.cursor = contraria(e) === undefined ? "" : "ew-resize");
    origen.movido ||= Math.abs(e.clientX - origen.x) > 5;
    if (origen.movido) alArrastrar(rango(e));
  };
  canvas.onpointerup = (e) => {
    if (!origen) return;
    if (origen.movido) alSoltar(rango(e));
    else alTocar(segundo(e));
    origen = null;
  };
  canvas.onpointercancel = () => (origen = null);
}

/** La tab con la nota que se arrastra donde va quedando. */
function conLaArrastrada() {
  if (!arrastrada) return tab;
  const notas = tab.notas.map((n) => (n.id === arrastrada.id ? arrastrada : n)).sort((a, b) => a.ini - b.ini);
  return { ...tab, notas };
}

/** En la canción entera se marca el solo que se va a sacar o, al improvisar, lo que se repite. */
const tramoALaVista = () => ({ solo: porSacar ?? tab?.tramo, improvisar: reproductor.bucle })[modo] ?? null;

elegirRango($("cancion"), {
  dur: () => cancion.dur,
  elegido: tramoALaVista,
  alArrastrar: (tramo) => {
    if (modo === "riffs") return;
    if (modo === "improvisar") return ponerBucle(tramo);
    porSacar = tramo;
    mostrarAyuda();
  },
  alSoltar: (tramo) => {
    if (modo === "riffs") return;
    if (modo === "improvisar") {
      ponerBucle(aCompases(tramo));
      return reproductor.ir(reproductor.bucle.desde);
    }
    // menos de dos segundos es un arrastre sin querer
    porSacar = tramo.hasta - tramo.desde >= 2 ? tramo : null;
    mostrarAyuda();
  },
  alTocar: (t) => {
    if (modo === "riffs") {
      const enCual = (r) => r.veces.find((v) => t >= v.desde && t < v.hasta);
      const cual = (riffs ?? []).findIndex(enCual);
      if (cual < 0) return;
      if (cual !== riff) practicarRiff(cual);
      return irA(Math.min(t - enCual(riffs[cual]).desde, reproductor.dur - 0.1));
    }
    if (modo === "improvisar") {
      if (t < reproductor.bucle?.desde || t > reproductor.bucle?.hasta) ponerBucle(null);
      return irA(t);
    }
    porSacar = null;
    if (!tab) reproductor.ir(t);
    else if (t >= tab.tramo.desde && t <= tab.tramo.hasta) irA(t - tab.tramo.desde);
    else porSacar = parteActual().posibles_solos.find((s) => t >= s.desde && t <= s.hasta) ?? null;
    mostrarAyuda();
  },
});

elegirRango($("melodia"), {
  dur: () => reproductor.dur,
  elegido: () => reproductor.bucle,
  alArrastrar: (bucle) => ponerBucle(bucle),
  alSoltar: (bucle) => {
    ponerBucle(bucle.hasta - bucle.desde > 0.4 ? bucle : null);
    reproductor.ir(bucle.desde);
  },
  alTocar: (t) => {
    if (t < reproductor.bucle?.desde || t > reproductor.bucle?.hasta) ponerBucle(null);
    irA(t);
  },
});

{
  const canvas = $("tab");
  let agarre = null;
  const bajo = ({ offsetX: x, offsetY: y }) => {
    const nota = notaEn(canvas, tab, reproductor.t, zoom, x, y);
    return { nota, indice: nota || modo === "escalas" ? -1 : acordeEn(canvas, tab, reproductor.t, zoom, x, y) };
  };
  /** Si el puntero toma la nota elegida para moverla, o su orilla para alargarla. Lo demás arrastra la tab. */
  const queToma = (e) => {
    const nota = !practica.activa && !reproductor.sonando && notaElegida();
    if (!nota) return null;
    if (enSuAsa(canvas, tab, nota, reproductor.t, zoom, e.offsetX, e.offsetY)) return "orilla";
    return bajo(e).nota === nota ? "nota" : null;
  };
  /** La nota como va quedando. Se mueve en el tiempo o de cuerda, no las dos cosas: así no se corre sin querer. */
  const arrastrar = ({ toma, eje, nota }, dx, y) => {
    const { desde, hasta } = editable();
    if (toma === "orilla") {
      const sigue = tab.notas.find((n) => n.cuerda === nota.cuerda && n.ini > nota.ini)?.ini ?? hasta;
      return { ...nota, fin: Math.max(nota.ini + 0.05, Math.min(sigue, calzar(nota.fin + dx / zoom, nota.id))) };
    }
    if (eje === "x") {
      const dura = nota.fin - nota.ini;
      const ini = Math.max(desde, Math.min(hasta - dura, calzar(nota.ini + dx / zoom, nota.id)));
      return { ...nota, ini, fin: ini + dura };
    }
    const cuerda = puntoEn(canvas, tab, reproductor.t, zoom, 0, y)?.cuerda;
    return { ...nota, ...lugaresDe(nota).find((l) => l.cuerda === cuerda) };
  };
  const dejar = async ({ toma, eje, nota }) => {
    const { ini, fin, cuerda } = arrastrada;
    if (toma === "nota" && eje === "y") {
      if (cuerda !== nota.cuerda) await cambiar({ tipo: "mover", nota: nota.id, cuerda });
    } else if (ini !== nota.ini || fin !== nota.fin) await enSuTramo({ tipo: "correr", nota: nota.id, ini, fin });
    arrastrada = null;
  };
  canvas.onpointerdown = (e) => {
    agarre = { x: e.clientX, y: e.clientY, t: reproductor.t, sonaba: reproductor.sonando, eje: null, toma: queToma(e), nota: notaElegida() };
    canvas.setPointerCapture(e.pointerId);
  };
  canvas.onpointermove = (e) => {
    if (!agarre) {
      const { nota, indice } = bajo(e);
      const toma = queToma(e);
      canvas.classList.toggle("sobre-nota", !toma && (Boolean(nota) || indice >= 0));
      canvas.classList.toggle("sobre-elegida", toma === "nota");
      canvas.classList.toggle("sobre-orilla", toma === "orilla");
      return;
    }
    const [dx, dy] = [e.clientX - agarre.x, e.clientY - agarre.y];
    if (!agarre.eje && Math.max(Math.abs(dx), agarre.toma ? Math.abs(dy) : 0) > 4) {
      agarre.eje = Math.abs(dx) > Math.abs(dy) ? "x" : "y";
      reproductor.pausar();
    }
    if (!agarre.eje) return;
    if (agarre.toma) arrastrada = arrastrar(agarre, dx, e.offsetY);
    else reproductor.ir(agarre.t - dx / zoom);
  };
  canvas.onpointerup = (e) => {
    if (!agarre) return;
    if (!agarre.eje) {
      const { nota, indice } = bajo(e);
      const punto = !agarre.sonaba && puntoEn(canvas, tab, reproductor.t, zoom, e.offsetX, e.offsetY);
      if (practica.activa) nota && irA(nota.ini);
      else if (modo === "escalas") nota && (reproductor.ir(nota.ini), agarre.sonaba || oir(nota));
      else if (indice >= 0) elegirAcorde(indice);
      else if (!nota && punto) ponerVacio(punto.segundo, punto.cuerda);
      else elegir(nota);
    } else if (agarre.toma) dejar(agarre);
    else if (agarre.sonaba) reproductor.tocar();
    else if (practica.activa) irA(reproductor.t);
    agarre = null;
  };
  canvas.onpointercancel = () => (agarre = arrastrada = null);
  canvas.onwheel = (e) => {
    e.preventDefault();
    if (!practica.activa) reproductor.ir(reproductor.t + (e.deltaX || e.deltaY) / zoom);
  };
}

{
  const canvas = $("mastil");
  const bajo = (e) => {
    if (practica.activa) return null; // lo que suene aquí lo oiría la entrada
    const que = eleccion();
    return que || modo === "escalas" ? lugarEn(canvas, tab, { eleccion: que, posicion: conTramo() ? null : tab.posiciones[posicion] }, e.offsetX, e.offsetY) : null;
  };
  canvas.onpointermove = (e) => canvas.classList.toggle("sobre-lugar", Boolean(bajo(e)));
  canvas.onclick = (e) => {
    const lugar = bajo(e);
    if (!lugar) return;
    if (modo === "escalas") return oir(notaSimple(tab.afinacion.cuerdas[lugar.cuerda] + lugar.traste));
    const nota = notaElegida();
    // la misma altura en otra cuerda conserva el bend
    const igual = nota && lugaresDe(nota).some((l) => l.cuerda === lugar.cuerda && l.traste === lugar.traste);
    if (!igual) pisar(lugar.cuerda, lugar.traste);
    else if (lugar.cuerda !== nota.cuerda) cambiar({ tipo: "mover", nota: nota.id, cuerda: lugar.cuerda });
  };
}

/** En el inicio, pasar el puntero o el archivo por encima hace sonar a la vista las cuerdas. */
{
  let anterior = null;
  const rasguear = (y) => {
    const { top, height } = $("cuerdas").getBoundingClientRect();
    impulsos.forEach((_, i) => {
      const cuerda = top + alturaDeCuerda(height, i, impulsos.length);
      if (anterior !== null && !calmo.matches && (anterior - cuerda) * (y - cuerda) <= 0 && y !== anterior) impulsos[i] = 1;
    });
    anterior = y;
  };
  $("soltar").onpointermove = (e) => rasguear(e.clientY);
  $("soltar").onpointerleave = () => (anterior = null);
  window.__TAURI__.webview.getCurrentWebview().onDragDropEvent(({ payload }) => {
    const { type, position, paths } = payload;
    if ($("ventana").dataset.vista === "espera") return; // de a una canción
    $("soltar").classList.toggle("encima", type === "enter" || type === "over");
    if (type === "enter" || type === "over") rasguear(position.y / devicePixelRatio);
    else anterior = null;
    if (type === "drop" && paths.length) abrir(paths[0]);
  });
}

/** Los popover se abren junto al botón que los llama, sin salirse de la ventana. */
function ubicar(cuadro, junto) {
  const cerca = junto.getBoundingClientRect();
  const cabeAbajo = cerca.bottom + cuadro.offsetHeight + 16 < innerHeight;
  cuadro.style.top = `${cabeAbajo ? cerca.bottom + 8 : cerca.top - cuadro.offsetHeight - 8}px`;
  cuadro.style.left = `${Math.max(12, Math.min(cerca.left, innerWidth - cuadro.offsetWidth - 12))}px`;
}
for (const boton of document.querySelectorAll("[popovertarget]")) {
  const cuadro = $(boton.getAttribute("popovertarget"));
  cuadro.ontoggle = ({ newState }) => {
    if (newState !== "open") return;
    ubicar(cuadro, boton);
    if (cuadro === $("tono")) verTono();
  };
}

// lo que se usó con el mouse no se queda con el foco, para que espacio y las flechas sigan siendo de la canción
let conMouse = false;
addEventListener("pointerdown", () => (conMouse = true), true);
addEventListener("keydown", () => (conMouse = false), true);
addEventListener("click", (e) => conMouse && e.target.closest("button")?.blur(), true);
addEventListener("change", (e) => conMouse && e.target.blur());

addEventListener("keydown", (e) => {
  if ($("ventana").dataset.vista !== "trabajo" || e.target.tagName === "SELECT" || $("escribir").contains(e.target)) return;
  if (e.target.type === "range" && e.key.startsWith("Arrow")) return;
  if (e.target === $("en-toda") && e.key === " ") return;
  if (e.target.tagName === "BUTTON" && [" ", "Enter"].includes(e.key)) return;
  if (e.key === "Escape" && document.querySelector(":popover-open")) return; // cierra eso y nada más
  const conNota = elegida !== null;
  const segundos = (cuantos) => reproductor.ir(reproductor.t + cuantos);
  const velocidad = (cuanto) => ponerVelocidad(Number($("velocidad").value) + cuanto);
  const soltarTramo = () => ((porSacar = null), mostrarAyuda());
  const siempre = { " ": alternar, Escape: soltarTramo, "-": () => moverVolumen(-10), "+": () => moverVolumen(10) };
  const conTab = tab && {
    ArrowLeft: () => (vacio ? moverVacio(-1, 0) : conNota ? elegirVecina(-1) : segundos(-1)),
    ArrowRight: () => (vacio ? moverVacio(1, 0) : conNota ? elegirVecina(1) : segundos(1)),
    ArrowUp: () => (vacio ? moverVacio(0, 1) : conNota ? moverElegida(1) : velocidad(5)),
    ArrowDown: () => (vacio ? moverVacio(0, -1) : conNota ? moverElegida(-1) : velocidad(-5)),
    Enter: () => (escrito ? ponerEscrito() : elegir(tab.notas.findLast((n) => n.ini <= reproductor.t + 0.05) ?? tab.notas[0])),
    Escape: () => (porSacar ? soltarTramo() : vacio || conNota || acorde !== null ? elegir(null) : ponerBucle(null)),
    ...(editable() && { a: agregarAqui }),
    ...((vacio || conNota) && Object.fromEntries([..."0123456789"].map((digito) => [digito, () => escribirTraste(digito)]))),
    l: repetir,
    g: siguientePista,
    m: alternarMetronomo,
    ...(tab.notas.length > 0 && { n: alternarPractica }),
    ...(!conTramo() && { ",": () => moverPosicion(-1), ".": () => moverPosicion(1) }),
    ...(conTramo() && cancion.instrumento === "guitarra" && { t: () => $("tono").togglePopover() }),
    ...(modo === "riffs" && { ",": () => cambiarDeRiff(-1), ".": () => cambiarDeRiff(1) }),
    ...(modo === "improvisar" && { f: pedirFrase }),
    ...(deMemoria() && { f: otrasNotas }),
    ...(conNota && { Backspace: borrarElegida, Delete: borrarElegida }),
  };
  // esperando notas no hay nada que corregir, y las flechas pasan de una a otra
  if (practica.activa) {
    delete conTab.Enter;
    delete conTab.f;
    delete conTab.a;
    conTab.Escape = () => practica.terminar();
    if (!reproductor.sonando) {
      conTab.ArrowLeft = () => practica.ir(practica.actual - 1);
      conTab.ArrowRight = () => practica.ir(practica.actual + 1);
    }
  }
  if (modo === "escalas") delete conTab.Enter; // aquí no se corrige
  // con ⌘ o Ctrl, las letras son del sistema, menos deshacer
  const deLaApp = e.metaKey || e.ctrlKey || e.altKey ? tab && { z: () => tab.cambios && deshacer() } : { ...siempre, ...conTab };
  const acciones = deLaApp || {};
  if (!acciones[e.key]) return;
  e.preventDefault();
  acciones[e.key]();
});

$("elegir").onclick = elegirArchivo;
$("otra").onclick = $("volver").onclick = irAlInicio;
$("escalas").onclick = verEscalas;
$("material").onchange = (e) => estudiar({ material: e.target.value });
$("dibujo").onchange = (e) => estudiar({ dibujo: e.target.value });
$("otras").onclick = otrasNotas;
for (const boton of $("ver").children) boton.onclick = () => verEnElMastil(boton.dataset.ver);
$("exportar").onclick = exportar;
$("sacar").onclick = () => sacar(porSacar);
$("de-nuevo").onclick = () => sacar(tab.tramo);
$("conservar").onclick = () => pedirTab("conservar");
$("borrar").onclick = borrarElegida;
$("traste-menos").onclick = () => pisar(notaElegida().cuerda, notaElegida().traste - 1);
$("traste-mas").onclick = () => pisar(notaElegida().cuerda, notaElegida().traste + 1);
$("deshacer").onclick = deshacer;
$("tocar").onclick = $("oir").onclick = alternar;
$("atras").onclick = compasAtras;
$("repetir").onclick = repetir;
$("no-repetir").onclick = () => ponerBucle(null);
$("metronomo").onclick = alternarMetronomo;
$("practicar").onclick = alternarPractica;
$("entrada").onchange = (e) => {
  practica.entrada = e.target.value;
  sinOir = performance.now();
  try {
    localStorage.setItem("entrada", practica.entrada);
  } catch {} // no se recuerda para la próxima, pero sirve ahora
  partirPractica();
};
$("acercar").onclick = () => (zoom = Math.min(600, zoom * 1.25));
$("alejar").onclick = () => (zoom = Math.max(45, zoom / 1.25));
$("velocidad").oninput = (e) => ponerVelocidad(Number(e.target.value));
$("nivel-general").oninput = (e) => ponerVolumen(Number(e.target.value));
ponerVolumen(guardado("volumen", 100));
$("subir").onclick = () => $("subir").setAttribute("aria-pressed", !presionado("subir"));
$("afinacion").onchange = (e) => (e.target.value === A_MANO ? escribirAfinacion() : afinar(e.target.value));
$("escritas").oninput = () => ((octavas = 0), entender());
$("mas-grave").onclick = () => (octavas--, entender());
$("mas-aguda").onclick = () => (octavas++, entender());
$("escribir").onsubmit = (e) => (e.preventDefault(), usarAfinacion());
$("instrumento").onchange = (e) => cambiarInstrumento(e.target.value);
$("idear").onclick = pedirFrase;
$("quitar").onclick = () => improvisar({ tipo: "quitar" });
$("bajar").onclick = () => moverPosicion(-1);
$("trepar").onclick = () => moverPosicion(1);
$("modo-escala").onchange = ponerEscala;
$("tonica").onchange = (e) => (modo === "escalas" ? estudiar({ tonica: Number(e.target.value) }) : ponerEscala());
$("raiz").onchange = $("clase").onchange = ponerAcorde;
for (const boton of $("modo").children) {
  boton.onclick = () => boton.dataset.modo !== modo && { solo: verSolo, riffs: verRiffs, improvisar: verImprovisar }[boton.dataset.modo]();
}
// una vez elegido, el teclado vuelve a ser de la canción
$("cancelar").onclick = () => {
  $("cancelar").disabled = true;
  $("detalle").textContent = "Cancelando.";
  invoke("cancelar");
};

$("actualizar").onclick = actualizar;

listen("avance", ({ payload }) => alAvanzar(payload));
listen("actualizando", alActualizar);

if (!navigator.userAgent.includes("Mac")) $("tecla-mando").textContent = "Ctrl";
leerColores();
oscuro.addEventListener("change", leerColores);
$("afinacion").append(
  ...(await invoke("afinaciones")).map(([clave, nombre]) => new Option(nombre, clave)),
  ...guardado("afinaciones", []).map(({ clave, nombre }) => new Option(nombre, clave)),
  new Option("Escribir otra…", A_MANO),
);
irAlInicio();
buscarVersion();
requestAnimationFrame(cuadro);
