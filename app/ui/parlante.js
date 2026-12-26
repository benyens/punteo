// Una nota suelta, para oírla al elegirla. Suena igual que en la tab porque la hace el mismo motor.

const SR = 44100;

export class Parlante {
  #invoke;
  #contexto = null;
  #salida = null;
  #volumen = 1;
  #sonando = null;

  constructor(invoke) {
    this.#invoke = invoke;
  }

  /** De 0 a 1. */
  set volumen(cuanto) {
    this.#volumen = cuanto;
    if (this.#salida) this.#salida.gain.value = cuanto;
  }

  async tocar(nota, cents) {
    if (!this.#contexto) {
      this.#contexto = new AudioContext(); // recién con el primer toque: antes, la ventana no lo deja sonar
      this.#salida = new GainNode(this.#contexto, { gain: this.#volumen });
      this.#salida.connect(this.#contexto.destination);
    }
    this.#contexto.resume();
    const muestras = new Float32Array(await this.#invoke("tocar_nota", { nota, cents }));
    const clip = this.#contexto.createBuffer(1, muestras.length, SR);
    clip.copyToChannel(muestras, 0);
    this.callar();
    this.#sonando = new AudioBufferSourceNode(this.#contexto, { buffer: clip });
    this.#sonando.connect(this.#salida);
    this.#sonando.start();
  }

  callar() {
    this.#sonando?.stop();
    this.#sonando = null;
  }
}

/** Una nota sin nada especial, para tocar un lugar del mástil. */
export const notaSimple = (midi) => ({ ini: 0, fin: 1, midi, fuerza: 1, ligada: false, slide: false, vibrato: false, bend: 0, curva: [] });
