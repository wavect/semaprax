export const RUN = 0n;
export const PAUSE = 1n;
export const CANCEL = 2n;
export const MAX_DELTA_US = 250000n;

/** One session: the last accepted frame and the state it produced. */
export class FrameSession {
  #runtime;
  #sequence;
  #elapsedUs;
  #mode;
  #world;

  constructor(runtime, { sequence = -1n, elapsedUs = 0n, mode = RUN, world = 0n } = {}) {
    this.#runtime = runtime;
    this.#sequence = sequence;
    this.#elapsedUs = elapsedUs;
    this.#mode = mode;
    this.#world = world;
  }

  /** The frame that follows the last accepted one. It is not submitted. */
  next(deltaUs, mode) {
    return Object.freeze({
      sequence: this.#sequence + 1n,
      elapsedUs: this.#elapsedUs + deltaUs,
      deltaUs,
      mode,
    });
  }

  /** Runs the checked update. A refusal or an exception leaves the session as it was. */
  submit({ sequence, elapsedUs, deltaUs, mode }) {
    const result = this.#runtime.functions["frame.update"](
      this.#sequence, this.#elapsedUs, this.#mode,
      sequence, elapsedUs, deltaUs, mode, this.#world,
    );
    if (result.ok) {
      this.#sequence = sequence;
      this.#elapsedUs = elapsedUs;
      this.#mode = mode;
      this.#world = result.value;
    }
    return result;
  }

  get world() {
    return this.#world;
  }
}
