// Runs on the browser's audio thread. The samples take turns by channel.
registerProcessor("incular-play", class extends AudioWorkletProcessor {
  constructor({ processorOptions: { channels, piece, ahead } }) {
    super();
    Object.assign(this, { channels, piece, ahead, pieces: [], used: 0, asked: 0, ready: 0 });
    this.port.onmessage = ({ data }) => {
      this.asked -= this.piece;
      this.ready += this.piece;
      this.pieces.push(data);
    };
  }
  process(_, [out]) {
    for (let frame = 0; frame < out[0].length && this.pieces.length; frame++) {
      const samples = this.pieces[0];
      out.forEach((channel, index) => {
        channel[frame] = samples[this.used * this.channels + Math.min(index, this.channels - 1)];
      });
      this.ready--;
      if (++this.used === this.piece) {
        this.pieces.shift();
        this.used = 0;
      }
    }
    while (this.ready + this.asked < this.ahead) {
      this.asked += this.piece;
      this.port.postMessage(null);
    }
    return true;
  }
});
registerProcessor("incular-record", class extends AudioWorkletProcessor {
  constructor({ processorOptions: { channels, piece } }) {
    super();
    Object.assign(this, { channels, heard: new Float32Array(channels * piece), filled: 0 });
  }
  process([input]) {
    if (!input.length) return true;
    for (let frame = 0; frame < input[0].length; frame++) {
      for (let channel = 0; channel < this.channels; channel++) {
        this.heard[this.filled++] = input[Math.min(channel, input.length - 1)][frame];
      }
      if (this.filled === this.heard.length) {
        this.port.postMessage(this.heard);
        this.filled = 0;
      }
    }
    return true;
  }
});
