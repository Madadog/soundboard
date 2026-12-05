class FM2OpProcessor extends AudioWorkletProcessor {
  constructor(options) {
    super();
    this.e = new FM2OpEngine(sampleRate, 16);
    this.e.emit = (m) => this.port.postMessage(m);
    this.n = 0;
    this.last = -1;
    // Messages arrive one at a time or batched in arrays (one per main-thread task).
    this.port.onmessage = (ev) => this.e.handle(ev.data);
    // Optional messages applied before the first block (used for offline renders).
    const init = options && options.processorOptions && options.processorOptions.init;
    if (Array.isArray(init)) for (let i = 0; i < init.length; i++) this.e.handle(init[i]);
  }
  process(inputs, outputs) {
    const o = outputs[0];
    if (o && o[0]) this.e.render(o[0], o[1] || o[0], o[0].length);
    if (++this.n >= 24) {
      this.n = 0;
      const c = this.e.activeCount();
      if (c !== this.last) {
        this.last = c;
        this.port.postMessage({ t: 'v', n: c });
      }
    }
    return true;
  }
}
registerProcessor('fm2op', FM2OpProcessor);
