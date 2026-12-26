// Reproducir un tramo de la canción, más lento sin cambiar el tono. Los segundos parten en 0 al inicio del tramo.

export class Reproductor {
  #audio = new Audio();
  #tramo = { desde: 0, hasta: 0 };
  #pendiente = 0; // dónde parar la aguja mientras el archivo carga
  #leido = 0; // última lectura de currentTime y cuándo se hizo, para mover la tab entre lecturas
  #cuando = 0;
  bucle = null;
  alCambiar = () => {};
  alDarLaVuelta = () => {};

  constructor() {
    this.#audio.onplay = this.#audio.onpause = () => this.alCambiar();
  }

  /** Prepara un tramo desde su inicio. Suena cuando reciba una fuente. */
  abrir(tramo) {
    this.pausar();
    this.#tramo = tramo;
    this.bucle = null;
    this.#pendiente = 0;
    this.#audio.removeAttribute("src");
    this.#audio.load();
  }

  /** Cambia lo que suena sin perder el lugar. */
  ponerFuente(fuente) {
    if (this.#audio.getAttribute("src") === fuente) return;
    const seguir = this.sonando;
    this.#pendiente = this.t;
    this.#audio.src = fuente;
    this.#audio.preservesPitch = true;
    this.#audio.onloadedmetadata = () => {
      this.#audio.currentTime = this.#tramo.desde + this.#pendiente;
      if (seguir) this.tocar();
    };
  }

  get dur() {
    return this.#tramo.hasta - this.#tramo.desde;
  }

  get sonando() {
    return !this.#audio.paused;
  }

  /** Dónde va, en segundos del tramo. Da la vuelta o se detiene cuando corresponde. */
  get t() {
    if (this.#audio.readyState === 0 || this.#audio.seeking) return this.#pendiente;
    const { currentTime, playbackRate } = this.#audio;
    if (!this.sonando) return this.#limitar(currentTime - this.#tramo.desde);
    // currentTime avanza a saltos; entre uno y otro se estima con el reloj
    if (currentTime !== this.#leido) [this.#leido, this.#cuando] = [currentTime, performance.now()];
    const desde = Math.min(0.25, (performance.now() - this.#cuando) / 1000) * playbackRate;
    const t = currentTime + desde - this.#tramo.desde;
    const fin = this.bucle?.hasta ?? this.dur;
    if (t < fin - 0.01) return Math.max(0, t);
    if (this.bucle) {
      this.ir(this.bucle.desde);
      this.alDarLaVuelta();
      return this.bucle.desde;
    }
    this.pausar();
    return this.dur;
  }

  #limitar = (t) => Math.max(0, Math.min(this.dur, t));

  ir(t) {
    this.#pendiente = this.#limitar(t);
    if (this.#audio.readyState > 0) this.#audio.currentTime = this.#tramo.desde + this.#pendiente;
  }

  tocar() {
    if (this.t >= this.dur - 0.05) this.ir(this.bucle?.desde ?? 0);
    return this.#audio.play().catch((error) => {
      // pausar o cambiar de pista mientras el archivo carga no es una falla
      if (error.name !== "AbortError") throw "No se pudo reproducir el audio.";
    });
  }

  pausar() {
    this.#audio.pause();
  }

  /** De 0 a 1. */
  set volumen(cuanto) {
    this.#audio.volume = cuanto;
  }

  velocidad(porciento) {
    this.#audio.defaultPlaybackRate = this.#audio.playbackRate = porciento / 100;
  }
}
