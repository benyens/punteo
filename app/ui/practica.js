// Practicar nota a nota: qué toca ahora y qué se está oyendo. No dibuja ni mueve la canción.

/** Notas que parten juntas son un solo paso. */
const JUNTAS = 0.045;

export class Practica {
  #invoke;
  #serie = 0; // para no hacer caso a avisos de antes de moverse
  #costaron = new Set();
  pasos = []; // { ini, notas }
  actual = 0;
  activa = false;
  entrada = null; // id de la entrada de audio
  otra = null; // la última equivocada, hasta que suene la buena
  nivel = 0;
  /** Se acertó, sonó otra o se cambió de paso. */
  alCambiar = () => {};
  /** Recibe el paso que salió bien. */
  alAcertar = () => {};
  /** Se tocó el último paso. Recibe cuántos costaron más de un intento. */
  alCompletar = () => {};
  alCortarse = () => {};

  constructor(invoke, listen) {
    this.#invoke = invoke;
    listen("oido", ({ payload }) => this.activa && this.#oir(payload));
  }

  get paso() {
    return this.pasos[this.actual];
  }

  /** Empieza, o sigue con otras notas, desde la primera que parte en `t` o después. */
  async empezar(notas, t) {
    this.pasos = [];
    for (const nota of notas) {
      const ultimo = this.pasos.at(-1);
      if (ultimo && nota.ini - ultimo.ini < JUNTAS) ultimo.notas.push(nota);
      else this.pasos.push({ ini: nota.ini, notas: [nota] });
    }
    if (!this.activa) this.nivel = 0;
    this.activa = this.pasos.length > 0;
    this.#costaron.clear();
    return this.ir(this.#desde(t));
  }

  irA(t) {
    return this.ir(this.#desde(t));
  }

  /** A un paso por su número. Antes del primero viene el último, y al revés. */
  ir(paso) {
    this.actual = (paso + this.pasos.length) % this.pasos.length;
    this.otra = null;
    this.alCambiar();
    return this.#pedir(this.pasos.map(({ notas }) => notas.map((n) => n.midi + n.bend)));
  }

  /** Deja de esperar mientras suena la canción, sin soltar la entrada. */
  callar() {
    return this.#pedir([]);
  }

  terminar() {
    if (!this.activa) return;
    this.activa = false;
    this.#invoke("dejar_de_practicar");
    this.alCambiar();
  }

  #desde(t) {
    const siguiente = this.pasos.findIndex(({ ini }) => ini >= t - 0.02);
    return Math.max(0, siguiente);
  }

  #pedir(pasos) {
    this.#serie += 1;
    return this.#invoke("practicar", { entrada: this.entrada, practica: { serie: this.#serie, pasos, desde: this.actual } });
  }

  #oir(aviso) {
    if (aviso.tipo === "nivel") this.nivel = aviso.valor;
    else if (aviso.tipo === "corte") {
      this.activa = false;
      this.alCortarse();
    } else if (aviso.serie === this.#serie) {
      if (aviso.tipo === "otra") {
        this.otra = aviso.nota;
        this.#costaron.add(this.actual);
      } else {
        this.otra = null;
        this.alAcertar(this.pasos[aviso.paso]);
        // el motor ya está esperando la siguiente: aquí solo se la alcanza
        this.actual = (aviso.paso + 1) % this.pasos.length;
        if (this.actual === 0) {
          this.alCompletar(this.#costaron.size);
          this.#costaron.clear();
        }
      }
      this.alCambiar();
    }
  }
}
