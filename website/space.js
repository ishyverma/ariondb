// The picture at the top: five sheets of memories, one per day, drawn with characters on a canvas.
// Drag to turn it, point at a square to see its name.
// window.memorySpace(root, days, graph) returns { show(day), pause(yes) }.
window.memorySpace = (root, days, graph) => {
  const canvas = root.querySelector("canvas"), g = canvas.getContext("2d"), labels = root.querySelector(".labels"), tip = root.querySelector(".tip");
  const calm = matchMedia("(prefers-reduced-motion: reduce)").matches;
  const nodes = graph.points.map(([name, kind, layer, x, z]) => ({ name, kind: graph.kinds[kind], layer, x, z, near: [] }));
  graph.links.forEach(([a, b]) => { nodes[a].near.push(b); nodes[b].near.push(a); });
  const keys = days.map((_, i) => nodes.findIndex((n) => n.layer === i && n.kind === "Memory"));

  /** Shortest way through the graph, as a list of nodes. */
  const route = (from, to) => {
    const came = new Map([[from, -1]]), queue = [from];
    for (const n of queue) for (const m of nodes[n].near) if (!came.has(m)) { came.set(m, n); queue.push(m); }
    if (!came.has(to)) return [to];
    const path = [to];
    while (path[0] !== from) path.unshift(came.get(path[0]));
    return path;
  };

  const tags = days.map((d) => {
    const li = document.createElement("li"), day = document.createElement("small"), text = document.createElement("span");
    day.textContent = d.day;
    text.textContent = d.text;
    li.append(day, text);
    labels.append(li);
    return li;
  });

  // Springs without overshoot. They keep their speed when the target changes, so any
  // change can be interrupted by the next one.
  const spring = (at = 0) => ({ at, to: at, speed: 0 });
  const step = (s, dt, response) => {
    const w = (2 * Math.PI) / response, x = s.at - s.to, k = s.speed + w * x, e = Math.exp(-w * dt);
    s.at = s.to + (x + k * dt) * e;
    s.speed = (s.speed - w * k * dt) * e;
  };
  const layers = days.map(() => ({ here: spring(), lit: spring() })), focus = spring();
  const DRIFT = 0.07; // radians a second, when nobody touches it
  let turn = 0.5, speed = DRIFT, now = days.length - 1, path = [], since = 0, clock = 0, last = 0, frame = 0;
  let paused = calm, seen = true, hover = -1, held = -1, drag = null, w = 0, h = 0, R = 0, cx = 0, cy = 0, gap = 0, at = [];

  const mix = (lit) => [130 + 125 * lit, 118 - 31 * lit, 112 - 86 * lit].map(Math.round).join(",");
  const lift = (l) => (1 - l.here.at) * gap * 0.45;
  function place(x, z, layer) {
    const s = Math.sin(turn), c = Math.cos(turn), X = x * c - z * s, Z = x * s + z * c, p = 1 + Z * 0.1;
    return [cx + X * R * p, cy - layer * gap + Z * R * 0.4 - lift(layers[layer]), Z];
  }
  const square = ([x, y], size) => g.fillRect(x - size / 2, y - size / 2, size, size);
  const stroke = (a, b, from = 0, to = 1) => {
    g.beginPath();
    g.moveTo(a[0] + (b[0] - a[0]) * from, a[1] + (b[1] - a[1]) * from);
    g.lineTo(a[0] + (b[0] - a[0]) * to, a[1] + (b[1] - a[1]) * to);
    g.stroke();
  };

  // Sheets are first painted small, one pixel for each character, and then written out as text.
  const CW = 7, CH = 9, RAMP = " .:-=+*#%", SHADES = 8;
  const small = document.createElement("canvas"), s = small.getContext("2d", { willReadFrequently: true });
  let letters = null;
  function cutLetters(dpr) {
    letters = document.createElement("canvas");
    letters.width = CW * dpr * RAMP.length;
    letters.height = CH * dpr * SHADES;
    const l = letters.getContext("2d");
    l.scale(dpr, dpr);
    l.font = '10px "Geist Mono", ui-monospace, Menlo, monospace';
    l.textAlign = "center";
    l.textBaseline = "middle";
    l.fillStyle = "#ff571a";
    for (let shade = 0; shade < SHADES; shade++) {
      l.globalAlpha = 0.25 + (0.75 * shade) / (SHADES - 1);
      [...RAMP].forEach((c, i) => l.fillText(c, (i + 0.5) * CW, (shade + 0.5) * CH));
    }
  }
  function write() {
    const { data } = s.getImageData(0, 0, small.width, small.height), lw = letters.width / RAMP.length, lh = letters.height / SHADES;
    for (let y = 0, i = 3; y < small.height; y++) for (let x = 0; x < small.width; x++, i += 4) {
      const v = data[i] / 255;
      if (v < 0.02) continue;
      const c = Math.min(RAMP.length - 1, 1 + Math.floor(v * 1.5 * RAMP.length)), shade = Math.min(SHADES - 1, Math.floor(v * 2.2 * SHADES));
      g.drawImage(letters, c * lw, shade * lh, lw, lh, x * CW, y * CH, CW, CH);
    }
  }

  function draw() {
    if (!letters) return; // not measured yet
    at = nodes.map((n) => place(n.x, n.z, n.layer));
    const dim = 1 - 0.6 * focus.at;
    g.clearRect(0, 0, w, h);
    g.lineWidth = 1;
    s.clearRect(0, 0, w, h);
    s.lineWidth = 6;
    layers.forEach((l, i) => {
      if (l.here.at < 0.02) return;
      const corners = [[-0.8, -0.8], [0.8, -0.8], [0.8, 0.8], [-0.8, 0.8]].map(([x, z]) => place(x, z, i));
      s.beginPath();
      corners.forEach(([x, y]) => s.lineTo(x, y));
      s.closePath();
      s.fillStyle = `rgba(0, 0, 0, ${l.here.at * dim * (0.04 + l.lit.at * 0.09)})`;
      s.fill();
      s.strokeStyle = `rgba(0, 0, 0, ${l.here.at * dim * (0.16 + l.lit.at * 0.4)})`;
      s.stroke();
    });
    write();
    for (const [a, b] of graph.links) {
      const la = layers[nodes[a].layer], lb = layers[nodes[b].layer], here = Math.min(la.here.at, lb.here.at);
      const lit = Math.min(la.lit.at, lb.lit.at);
      if (here * lit < 0.02) continue; // only what is true now shows its links
      const front = 0.65 + (at[a][2] + at[b][2]) * 0.2;
      g.strokeStyle = `rgba(${mix(lit)}, ${here * front * dim * lit * 0.6})`;
      stroke(at[a], at[b]);
    }
    nodes.forEach((n, i) => {
      const l = layers[n.layer];
      if (l.here.at < 0.02) return;
      g.fillStyle = `rgba(${mix(l.lit.at)}, ${l.here.at * dim * (0.78 + at[i][2] * 0.25) * (0.55 + l.lit.at * 0.45)})`;
      square(at[i], n.kind === "Memory" ? 9 : 3.6);
    });
    if (held >= 0) {
      g.strokeStyle = g.fillStyle = `rgba(255, 233, 224, ${focus.at})`;
      const near = nodes[held].near.filter((k) => layers[nodes[k].layer].here.to);
      near.forEach((k) => stroke(at[held], at[k]));
      near.forEach((k) => square(at[k], 5));
      g.fillStyle = `rgba(255, 87, 26, ${focus.at})`;
      square(at[held], 10);
      const right = at[held][0] + 20 + tip.offsetWidth < w;
      tip.style.transform = `translate(${(right ? at[held][0] + 18 : at[held][0] - 18 - tip.offsetWidth).toFixed(1)}px, ${(at[held][1] - tip.offsetHeight - 10).toFixed(1)}px)`;
    }
    // The search: a bright line that runs through the graph to the day's memory.
    else if (!paused && path.length > 1) {
      const t = ((clock - since) / 1700) * (path.length + 1.5), legs = path.length - 1;
      g.strokeStyle = "#ffe9e0";
      g.lineWidth = 2;
      for (let i = 0; i < legs; i++) {
        const from = Math.max(0, Math.min(1, t - i - 1.8)), to = Math.min(1, t - i);
        if (to > 0 && from < 1) stroke(at[path[i]], at[path[i + 1]], from, to);
      }
      const ring = (t - legs) / 1.8;
      if (ring > 0 && ring < 1) {
        const [x, y] = at[path[legs]], size = 10 + ring * 30;
        g.lineWidth = 1.5;
        g.strokeStyle = `rgba(255, 233, 224, ${1 - ring})`;
        g.strokeRect(x - size / 2, y - size / 2, size, size);
      }
    }
  }

  const resting = () => paused && !drag && Math.abs(speed) < 0.002 &&
    [focus, ...layers.flatMap((l) => [l.here, l.lit])].every((s) => Math.abs(s.at - s.to) < 0.002);
  function tick(t) {
    const dt = Math.min(50, last ? t - last : 16) / 1000;
    last = t;
    clock += dt * 1000;
    for (const l of layers) {
      step(l.here, dt, 0.5);
      step(l.lit, dt, 0.5);
    }
    step(focus, dt, 0.22);
    if (hover < 0 && focus.at < 0.02) held = -1;
    if (!drag) {
      // A throw slows down the way scrolling does, then settles into the drift.
      const rest = paused || hover >= 0 ? 0 : DRIFT;
      speed = rest + (speed - rest) * Math.exp(-dt / (hover >= 0 || (paused && Math.abs(speed) <= DRIFT) ? 0.12 : 0.5));
      turn += speed * dt;
    }
    if (clock - since > 4200) start();
    draw();
    if (resting()) frame = 0;
    else frame = requestAnimationFrame(tick);
  }
  function wake() {
    if (frame || !seen) return;
    last = 0;
    frame = requestAnimationFrame(tick);
  }
  function sleep() {
    cancelAnimationFrame(frame);
    frame = 0;
  }
  function start() {
    since = clock;
    const today = nodes.map((n, i) => i).filter((i) => nodes[i].layer === now && i !== keys[now]);
    path = route(today[Math.floor(Math.random() * today.length)], keys[now]);
  }

  // Pointing and turning.
  const point = (e) => {
    const box = canvas.getBoundingClientRect();
    return [e.clientX - box.left, e.clientY - box.top];
  };
  function find([x, y], reach) {
    let best = -1, least = reach;
    nodes.forEach((n, i) => {
      if (!layers[n.layer].here.to) return;
      const d = Math.hypot(at[i][0] - x, at[i][1] - y);
      if (d < least) [best, least] = [i, d];
    });
    return best;
  }
  function look(i) {
    if (i === hover) return;
    hover = i;
    focus.to = i < 0 ? 0 : 1;
    tip.classList.toggle("on", i >= 0);
    if (i >= 0) {
      held = i;
      const links = nodes[i].near.filter((k) => layers[nodes[k].layer].here.to).length;
      tip.firstElementChild.textContent = nodes[i].name;
      tip.lastElementChild.textContent = `${nodes[i].kind} · ${links} ${links === 1 ? "link" : "links"}`;
    }
    wake();
  }
  canvas.addEventListener("pointerdown", (e) => {
    if (!e.isPrimary || e.button) return;
    canvas.setPointerCapture(e.pointerId);
    drag = { x: e.clientX, turn, moved: false, trail: [[e.timeStamp, e.clientX]] };
    speed = 0; // catch it, even while it spins
    wake();
  });
  canvas.addEventListener("pointermove", (e) => {
    if (!drag) {
      if (e.pointerType === "mouse") look(find(point(e), 22));
      return;
    }
    const by = e.clientX - drag.x;
    if (!drag.moved && Math.abs(by) < 6) return;
    if (!drag.moved) {
      // Start from here, or the picture would jump by the distance we waited for.
      drag.moved = true;
      drag.x = e.clientX;
      look(-1);
      canvas.classList.add("held");
    }
    turn = drag.turn - (e.clientX - drag.x) / R;
    drag.trail.push([e.timeStamp, e.clientX]);
    while (drag.trail.length > 2 && e.timeStamp - drag.trail[0][0] > 90) drag.trail.shift();
  });
  const drop = (e) => {
    if (!drag) return;
    const { moved, trail } = drag, [t0, x0] = trail[0], [t1, x1] = trail.at(-1);
    drag = null;
    canvas.classList.remove("held");
    // Let go at the finger's own speed. If it had stopped first, there is nothing to throw.
    if (moved && !calm && t1 > t0 && e.timeStamp - t1 < 60) speed = Math.max(-9, Math.min(9, (-(x1 - x0) / R / (t1 - t0)) * 1000));
    if (!moved && e.type === "pointerup" && e.pointerType !== "mouse") {
      const i = find(point(e), 30);
      look(i === hover ? -1 : i);
    }
    wake();
  };
  canvas.addEventListener("pointerup", drop);
  canvas.addEventListener("pointercancel", drop);
  canvas.addEventListener("pointerleave", (e) => e.pointerType === "mouse" && !drag && look(-1));

  new ResizeObserver(() => {
    const dpr = Math.min(2, devicePixelRatio || 1);
    w = canvas.clientWidth;
    h = canvas.clientHeight;
    canvas.width = w * dpr;
    canvas.height = h * dpr;
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    small.width = Math.ceil(w / CW);
    small.height = Math.ceil(h / CH);
    s.setTransform(1 / CW, 0, 0, 1 / CH, 0, 0);
    cutLetters(dpr);
    const wide = w > 460;
    R = Math.min(w * (wide ? 0.3 : 0.245), h * 0.4);
    cx = R * 1.24;
    cy = h * 0.79;
    gap = h * 0.152;
    tags.forEach((li, i) => (li.style.transform = `translate(${(cx + R * 1.24).toFixed(1)}px, ${(cy - i * gap).toFixed(1)}px) translateY(-50%)`));
    draw();
  }).observe(canvas);
  document.fonts.load('10px "Geist Mono"').then(() => letters && cutLetters(canvas.width / w));
  new IntersectionObserver(([e]) => {
    seen = e.isIntersecting;
    if (seen) wake();
    else sleep();
  }).observe(canvas);

  return {
    show(day) {
      now = day;
      layers.forEach((l, i) => {
        l.here.to = i <= day ? 1 : 0;
        l.lit.to = days[day].known.includes(i) ? 1 : 0;
        if (calm) (l.here.at = l.here.to), (l.lit.at = l.lit.to);
        tags[i].className = i > day ? "later" : l.lit.to ? "" : "old";
        tags[i].toggleAttribute("aria-hidden", i > day);
      });
      if (hover >= 0 && nodes[hover].layer > day) look(-1);
      start();
      wake();
    },
    pause(yes) {
      paused = yes || calm;
      wake();
    },
  };
};
