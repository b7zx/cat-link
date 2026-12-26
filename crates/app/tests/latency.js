// Measures the friend's side from inside the page.
(() => {
  if (window.catlinkMeasured) return;
  window.catlinkMeasured = true;
  const say = (...p) => chrome.webview.postMessage("note\t" + p.join(" "));
  const v = document.getElementById("picture"), wait = ms => new Promise(r => setTimeout(r, ms));
  const mid = a => { a.sort((x, y) => x - y); return a.length ? `${a[a.length >> 1].toFixed(1)} (p95 ${a[a.length * .95 | 0].toFixed(1)})` : "none"; };
  let sent = 0;
  const send = RTCDataChannel.prototype.send;
  RTCDataChannel.prototype.send = function (x) { sent = sent || performance.now(); return send.call(this, x); };
  (async () => {
    await wait(1000);
    const total = [], decode = [], show = [], gaps = [];
    let last = 0;
    const each = (now, m) => {
      if (m.receiveTime) { total.push(m.expectedDisplayTime - m.receiveTime); decode.push(m.processingDuration * 1000); show.push(m.expectedDisplayTime - m.receiveTime - m.processingDuration * 1000); }
      if (last) gaps.push(m.expectedDisplayTime - last);
      last = m.expectedDisplayTime;
      v.requestVideoFrameCallback(each);
    };
    v.requestVideoFrameCallback(each);
    const key = [], first = [], busy = [];
    const act = async (list, make, pause) => { await wait(pause); sent = 0; const t = performance.now(); make(); for (let i = 0; i < 40 && !sent; i++) await new Promise(r => { const c = new MessageChannel(); c.port1.onmessage = r; c.port2.postMessage(0); }).then(() => sent || wait(1)); if (sent) list.push(sent - t); };
    for (let i = 0; i < 30; i++) {
      await act(key, () => dispatchEvent(new KeyboardEvent(i % 2 ? "keyup" : "keydown", { code: "KeyW", cancelable: true })), 50);
    }
    // A mouse that reports 1000 times a second: how long each movement waits.
    let n = 0, stamps = [];
    RTCDataChannel.prototype.send = function (x) { const t = performance.now(); if (typeof x === "string" && x[0] !== "~") { for (const s of stamps) busy.push(t - s); stamps = []; } return send.call(this, x); };
    const end = performance.now() + 1500;
    while (performance.now() < end) {
      stamps.push(performance.now());
      dispatchEvent(new PointerEvent("pointerrawupdate", { clientX: innerWidth / 2 + (n++ % 200), clientY: innerHeight / 2 }));
      const until = performance.now() + 1;
      while (performance.now() < until) await new Promise(r => { const c = new MessageChannel(); c.port1.onmessage = r; c.port2.postMessage(0); });
    }
    say("RESULT frames", (1000 / (gaps.reduce((a, b) => a + b, 0) / gaps.length)).toFixed(0), "a second");
    say("RESULT picture: arrived to shown", mid(total), "ms, of that decoding", mid(decode), ", waiting for the screen", mid(show));
    say("RESULT input: key to network", mid(key), "ms, busy mouse to network", mid(busy), "ms");
    chrome.webview.postMessage("do\tleave");
  })();
})();
