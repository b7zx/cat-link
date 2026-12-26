// Tells the app what the friend's keyboard and mouse do in this window.
(() => {
  "use strict";
  if (window.top !== window || location.origin !== "https://catlink.invalid") return;
  const tell = (...parts) => chrome.webview.postMessage(parts.join("\t"));
  let on = false, relative = false, locking = false, left = [0, 0], last = "";

  // Where the picture is, without the black bars around it.
  function field() {
    const v = document.getElementById("picture");
    if (!v || !v.videoWidth) return null;
    const by = Math.min(innerWidth / v.videoWidth, innerHeight / v.videoHeight), w = v.videoWidth * by, h = v.videoHeight * by;
    return { x: (innerWidth - w) / 2, y: (innerHeight - h) / 2, w, h };
  }
  function spot(e) {
    const f = field();
    if (!f) return [-1, -1];
    const x = (e.clientX - f.x) / f.w, y = (e.clientY - f.y) / f.h;
    return x < 0 || y < 0 || x >= 1 || y >= 1 ? [-1, -1] : [Math.round(x * 65535), Math.round(y * 65535)];
  }

  async function grab() {
    if (locking || document.pointerLockElement) return;
    locking = true;
    const root = document.documentElement;
    try {
      // Raw movement where the system has it.
      await root.requestPointerLock({ unadjustedMovement: true }).catch(() => root.requestPointerLock());
    } catch (e) {
      tell("note", "mouse: " + e.message);
    }
    locking = false;
    if (!relative) document.exitPointerLock();
  }

  window.catlinkHands = {
    async hold(now, moving, whole, keys) {
      const was = on;
      on = now;
      relative = moving;
      document.documentElement.style.cursor = moving ? "none" : "";
      if (moving) {
        left = [0, 0];
        grab();
      } else if (document.pointerLockElement) document.exitPointerLock();
      if (!now) navigator.keyboard.unlock();
      else await navigator.keyboard.lock(whole ? undefined : keys).catch(e => tell("note", "keyboard: " + e.message));
      if (now && !was) catlinkHear("hover\t-1\t-1");
    },
    async full(now) {
      try {
        if (now && !document.fullscreenElement) await document.documentElement.requestFullscreen({ navigationUI: "hide" });
        else if (!now && document.fullscreenElement) await document.exitFullscreen();
      } catch (e) {
        tell("note", "full screen: " + e.message);
      }
    }
  };

  const stop = e => { e.preventDefault(); e.stopImmediatePropagation(); };
  const listen = (kind, act) => addEventListener(kind, act, { capture: true, passive: false });

  function front() {
    const now = document.hasFocus() ? "1" : "0";
    if (now !== last) tell("front", last = now);
  }
  listen("focus", front);
  listen("blur", front);
  addEventListener("load", front);

  // How often this screen shows a new picture. The host can send as many when it knows.
  function count(last, gaps) {
    requestAnimationFrame(now => {
      if (last) gaps.push(now - last);
      if (gaps.length < 90) return count(now, gaps);
      const usual = [...gaps].sort((a, b) => a - b)[45], even = gaps.filter(g => Math.abs(g - usual) < usual * .2);
      tell("screen", Math.round(1000 * even.length / even.reduce((a, b) => a + b, 0)));
    });
  }
  addEventListener("load", () => count(0, []));

  function key(e, down) {
    stop(e);
    // Hosts never pass this one on, so no game misses it.
    if (e.code === "F10" && e.ctrlKey && e.shiftKey) {
      if (down && !e.repeat) catlinkHear("overlay");
      return;
    }
    if (on) tell("key", e.code, down ? 1 : 0);
    else if (down && !e.repeat && e.code === "Enter") tell("do", "keep");
    else if (down && !e.repeat && e.code === "F11") tell("do", "size");
  }
  listen("keydown", e => key(e, true));
  listen("keyup", e => key(e, false));

  function move(e) {
    if (!on) return;
    if (relative) {
      if (!document.pointerLockElement) return;
      // Scaled screens give parts of a step, which would otherwise get lost.
      left = [left[0] + e.movementX, left[1] + e.movementY];
      const [x, y] = left.map(Math.trunc);
      left = [left[0] - x, left[1] - y];
      if (x || y) tell("slide", x, y);
    } else {
      const [x, y] = spot(e);
      if (x >= 0) tell("point", x, y);
    }
  }
  listen("pointerrawupdate", move);
  listen("mousemove", e => {
    if (on) return;
    catlinkHear("hover\t" + e.clientX + "\t" + e.clientY);
    tell("moved");
  });
  function click(e, down) {
    stop(e);
    if (!on) {
      if (e.button === 0) catlinkHear("press\t" + e.clientX + "\t" + e.clientY + "\t" + (down ? 1 : 0));
      return;
    }
    if (relative && down) grab();
    tell("button", e.button, down ? 1 : 0, ...spot(e));
  }
  listen("mousedown", e => click(e, true));
  listen("mouseup", e => click(e, false));
  listen("wheel", e => {
    stop(e);
    if (on) tell("wheel", Math.round(-e.wheelDeltaX) || 0, Math.round(e.wheelDeltaY) || 0);
  });
  for (const kind of ["contextmenu", "dragstart", "selectstart", "auxclick", "dblclick"]) listen(kind, stop);
})();
