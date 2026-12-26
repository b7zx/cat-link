address => {
  "use strict";
  if (window.top !== window || location.origin !== "https://catlink.invalid") return;
  const taken = new Uint8Array(1);
  let line = null;
  // The page starts on its codecs when it hears about the room, even if no frame ever uses it.
  const begin = () => catlinkRoom(new ArrayBuffer(64));
  window.catlinkFeed = () => {
    if (line && line.readyState === WebSocket.OPEN) return begin();
    if (line && line.readyState === WebSocket.CONNECTING) return;
    line = new WebSocket(address);
    line.binaryType = "arraybuffer";
    line.onopen = begin;
    line.onclose = () => chrome.webview.postMessage("note\tthe way for frames closed");
    line.onmessage = e => {
      const head = new DataView(e.data);
      try {
        catlinkFrame({ data: e.data, at: 16, width: head.getUint32(0, true), height: head.getUint32(4, true), time: head.getFloat64(8, true) });
      } finally {
        line.send(taken);
      }
    };
  };
}
