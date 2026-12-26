// A moving picture for tests, handed over the way captured frames are.
(() => {
  const width = 1280, height = 720, size = width * height * 3 / 2, room = new ArrayBuffer(4096 + 3 * size), full = new Int32Array(room, 0, 16);
  let n = 0;
  catlinkRoom(room);
  setInterval(() => {
    const slot = [0, 1, 2].find(i => !full[i]);
    if (slot === undefined) return;
    const at = 4096 + slot * size, data = new Uint8Array(room, at, size);
    data.fill(128, width * height);
    for (let y = 0; y < height; y++) data.fill(40 + (y + n * 4) % 180, y * width, y * width + width);
    n++;
    full[slot] = 1;
    catlinkHear(["f", slot, at, width, height, Math.round(performance.now() * 1000)].join(" "));
  }, 33);
})();
