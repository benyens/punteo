// Una nota suelta, para oírla al elegirla. Suena igual que en la tab porque la hace el mismo motor.

const SR = 44100;

export class Parlante {
  #invoke;
  #contexto = null;
  #sonando = null;

  constructor(invoke) {
    this.#invoke = invoke;
  }

  async tocar(nota, cents) {
    this.#contexto ??= new AudioContext(); // recién con el primer toque: antes, la ventana no lo deja sonar
    this.#contexto.resume();
    const muestras = new Float32Array(await this.#invoke("tocar_nota", { nota, cents }));
    const clip = this.#contexto.createBuffer(1, muestras.length, SR);
    clip.copyToChannel(muestras, 0);
    this.callar();
    this.#sonando = new AudioBufferSourceNode(this.#contexto, { buffer: clip });
    this.#sonando.connect(this.#contexto.destination);
    this.#sonando.start();
  }

  callar() {
    this.#sonando?.stop();
    this.#sonando = null;
  }
}

/** Una nota sin nada especial, para tocar un lugar del mástil. */
export const notaSimple = (midi) => ({ ini: 0, fin: 1, midi, fuerza: 1, ligada: false, slide: false, vibrato: false, bend: 0, curva: [] });
