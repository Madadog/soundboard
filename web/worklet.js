// The synth's AudioWorklet processor. It runs the engine's own wasm module (built from
// crates/worklet: plain exported functions, no imports) on the audio thread. The page sends
// message batches as bytes over the port; events come back the same way after each block.
class Synth extends AudioWorkletProcessor {
  constructor(options) {
    super();
    this.ex = null;
    this.queue = [];
    this.mem = null;
    this.n = 0;
    this.port.onmessage = (e) => {
      if (this.ex) this.feed(e.data);
      else this.queue.push(e.data);
    };
    WebAssembly.instantiate(options.processorOptions.wasm, {}).then(
      ({ instance }) => {
        this.ex = instance.exports;
        this.ex.init(sampleRate);
        for (const b of this.queue) this.feed(b);
        this.queue = [];
        this.port.postMessage("ready");
      },
      (err) => this.port.postMessage("could not start the engine: " + err),
    );
  }

  feed(bytes) {
    const n = bytes.length;
    const p = this.ex.in_buf(n);
    new Uint8Array(this.ex.memory.buffer, p, n).set(bytes);
    this.ex.handle(n);
  }

  process(_inputs, outputs) {
    const out = outputs[0];
    if (!this.ex) return true;
    const n = out[0].length;
    let evs;
    try {
      evs = this.ex.render(n);
    } catch (err) {
      this.ex = null;
      this.port.postMessage("the engine stopped: " + err);
      return true;
    }
    // Views on the module's memory are remade only when it grows or the block size changes.
    const buf = this.ex.memory.buffer;
    if (buf !== this.mem || n !== this.n) {
      this.mem = buf;
      this.n = n;
      this.l = new Float32Array(buf, this.ex.out_l(), n);
      this.r = new Float32Array(buf, this.ex.out_r(), n);
    }
    out[0].set(this.l);
    if (out[1]) out[1].set(this.r);
    if (evs) {
      const b = new Uint8Array(buf, this.ex.ev_ptr(), evs).slice();
      this.port.postMessage(b, [b.buffer]);
    }
    return true;
  }
}

registerProcessor("synth", Synth);
