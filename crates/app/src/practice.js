// Draws the practice picture and hands it over the way captured frames are.
(() => {
  "use strict";
  const width = 1280, height = 720, size = width * height * 3 / 2, room = new ArrayBuffer(4096 + 3 * size), full = new Int32Array(room, 0, 16);
  const pen = new OffscreenCanvas(width, height).getContext("2d", { willReadFrequently: true });
  let state = { held: [], x: 0, y: 0, sx: 0, sy: 0, wx: 0, wy: 0, clicks: 0, captured: false }, frames = 0;
  window.catlinkPractice = now => { state = now; };
  catlinkRoom(room);

  const wrap = (n, most) => ((n % most) + most) % most;
  function draw() {
    pen.fillStyle = "#18202a";
    pen.fillRect(0, 0, width, height);
    pen.strokeStyle = "#2c3a4a";
    pen.lineWidth = 2;
    const [ox, oy] = state.captured ? [wrap(-state.sx, 80), wrap(-state.sy, 80)] : [0, 0];
    pen.beginPath();
    for (let x = ox; x < width; x += 80) { pen.moveTo(x, 0); pen.lineTo(x, height); }
    for (let y = oy; y < height; y += 80) { pen.moveTo(0, y); pen.lineTo(width, y); }
    pen.stroke();
    // Something that always moves, to see how smooth it is.
    pen.fillStyle = "#62c67f";
    pen.fillRect(wrap(frames++ * 6, width + 80) - 80, height - 24, 80, 12);

    // Much detail that keeps changing, as hard to compress as a game in motion.
    if (state.busy) for (let i = 0; i < 6000; i++) {
      pen.fillStyle = "hsl(" + (Math.random() * 360 | 0) + " 60% 45%)";
      pen.fillRect(Math.random() * width, 330 + Math.random() * 350, 6, 6);
    }
    pen.fillStyle = "#fff";
    pen.font = "700 34px sans-serif";
    pen.fillText("Practice: nothing on this PC is touched", 48, 70);
    pen.font = "24px sans-serif";
    const rows = [
      "Held: " + (state.held.join(", ") || "nothing"),
      "Clicks: " + state.clicks + "     Wheel: " + state.wy + (state.wx ? " / " + state.wx : ""),
      "Mouse: " + (state.captured ? "captured, moved " + state.sx + ", " + state.sy : "pointing"),
      "M switches the mouse between pointing and captured, like a shooter does",
      "N makes the picture hard to send, like a game in motion",
      "Ctrl+Shift+F9 releases your mouse and keyboard, Ctrl+Shift+F10 shows numbers"
    ];
    rows.forEach((r, i) => pen.fillText(r, 48, 130 + i * 40));

    const x = state.captured ? width / 2 : state.x / 65535 * (width - 1), y = state.captured ? height / 2 : state.y / 65535 * (height - 1);
    pen.strokeStyle = state.held.some(h => h.startsWith("Mouse")) ? "#f0b040" : "#62c67f";
    pen.lineWidth = 4;
    pen.beginPath();
    pen.arc(x, y, 16, 0, 7);
    pen.moveTo(x - 26, y); pen.lineTo(x + 26, y);
    pen.moveTo(x, y - 26); pen.lineTo(x, y + 26);
    pen.stroke();
  }

  function frame() {
    const slot = [0, 1, 2].find(i => !full[i]);
    if (slot === undefined) return;
    draw();
    const from = pen.getImageData(0, 0, width, height).data, at = 4096 + slot * size, to = new Uint8Array(room, at, size);
    for (let i = 0, p = 0; i < width * height; i++, p += 4) to[i] = 16 + (47 * from[p] + 157 * from[p + 1] + 16 * from[p + 2] >> 8);
    let uv = width * height;
    for (let y = 0; y < height; y += 2) for (let x = 0; x < width; x += 2) {
      const p = (y * width + x) * 4, r = from[p], g = from[p + 1], b = from[p + 2];
      to[uv++] = 128 + (-26 * r - 87 * g + 112 * b >> 8);
      to[uv++] = 128 + (112 * r - 102 * g - 10 * b >> 8);
    }
    full[slot] = 1;
    catlinkHear(["f", slot, at, width, height, Math.round(performance.now() * 1000)].join(" "));
  }
  setInterval(frame, 1000 / 60);
})();
