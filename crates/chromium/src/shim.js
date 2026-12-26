// Stands in for WebView2, so page.js is the same on every system.
(() => {
  "use strict";
  if (window.top !== window || location.origin !== "https://catlink.invalid") return;
  const send = window.catlinkSend, heard = { message: [], sharedbufferreceived: [] };
  delete window.catlinkSend;
  const webview = { postMessage: text => send(text), addEventListener: (kind, act) => heard[kind].push(act) };
  if (!window.chrome) window.chrome = {};
  Object.defineProperty(window.chrome, "webview", { value: webview });
  window.catlinkHear = text => { for (const act of heard.message) act({ data: text }); };
  window.catlinkRoom = buffer => { for (const act of heard.sharedbufferreceived) act({ getBuffer: () => buffer }); };
})();
