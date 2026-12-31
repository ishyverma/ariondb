// The picture at the top: a cloud of connected memories, drawn on a canvas.
// Now and then a search runs through it and ends at a memory. Drag to turn it, point at a dot to see its name.
window.memorySpace = (root, answers, graph) => {
  const canvas = root.querySelector("canvas"), g = canvas.getContext("2d"), tip = root.querySelector(".tip");
  const calm = matchMedia("(prefers-reduced-motion: reduce)").matches;
  const nodes = graph.points.map(([name, kind]) => ({ name, kind: graph.kinds[kind], near: [] }));
  graph.links.forEach(([a, b]) => { nodes[a].near.push(b); nodes[b].near.push(a); });
  scatter();

  /** A loose cloud: the best connected dots crowd the middle, the others hang around it. The same one on every visit. */
  function scatter() {
    let seed = 11;
    const random = () => ((seed = (seed * 16807) % 2147483647) / 2147483647);
    [...nodes].sort((a, b) => b.near.length - a.near.length).forEach((n, rank) => {
      const y = random() * 2 - 1, angle = random() * 2 * Math.PI, flat = Math.sqrt(1 - y * y);
      const r = (0.24 + 0.9 * (rank / nodes.length) ** 0.6) * (0.6 + 0.6 * random());
      Object.assign(n, { x: Math.cos(angle) * flat * r, y: y * r, z: Math.sin(angle) * flat * r });
    });
    // Linked dots pull each other a little closer, so the lines are not all long.
    for (let pass = 0; pass < 3; pass++) for (const n of nodes) for (const k of ["x", "y", "z"]) {
      n[k] += (n.near.reduce((sum, m) => sum + nodes[m][k], 0) / Math.max(1, n.near.length) - n[k]) * 0.1;
    }
    const far = nodes.map((n) => Math.hypot(n.x, n.y, n.z)).sort((a, b) => a - b).at(-16);
    for (const n of nodes) {
      const fit = 1 / Math.max(far, Math.hypot(n.x, n.y, n.z));
      n.x *= fit;
      n.y *= fit;
      n.z *= fit;
    }
  }
  const goals = answers.map((text) => nodes.findIndex((n) => n.name === text && n.kind === "Memory")).filter((i) => i >= 0);

  /** Shortest way through the graph, as a list of nodes. */
  const route = (from, to) => {
    const came = new Map([[from, -1]]), queue = [from];
    for (const n of queue) for (const m of nodes[n].near) if (!came.has(m)) { came.set(m, n); queue.push(m); }
    if (!came.has(to)) return [to];
    const path = [to];
    while (path[0] !== from) path.unshift(came.get(path[0]));
    return path;
  };

  const DRIFT = 0.06, TILT = 0.32; // radians a second when nobody touches it, and how far it leans
  const DRAW = 1500, HOLD = 5200, REST = 6400; // milliseconds: the search, the answer, and the pause after it
  let turn = 0.5, speed = calm ? 0 : DRIFT, focus = 0, path = [], since = 0, clock = 0, last = 0, frame = 0, round = 0;
  let seen = true, hover = -1, held = -1, drag = null, w = 0, h = 0, R = 0, at = [];

  function place({ x, y, z }) {
    const s = Math.sin(turn), c = Math.cos(turn), X = x * c - z * s, Z = x * s + z * c;
    const Y = y * Math.cos(TILT) + Z * Math.sin(TILT), D = Z * Math.cos(TILT) - y * Math.sin(TILT), p = 1 + D * 0.14;
    return [w / 2 + X * R * p, h / 2 - Y * R * p, D];
  }
  const square = ([x, y], size) => g.fillRect(x - size / 2, y - size / 2, size, size);
  const line = (a, b, to = 1) => {
    g.moveTo(a[0], a[1]);
    g.lineTo(a[0] + (b[0] - a[0]) * to, a[1] + (b[1] - a[1]) * to);
  };
  const stroke = (color, width, lines) => {
    g.strokeStyle = color;
    g.lineWidth = width;
    g.beginPath();
    lines();
    g.stroke();
  };
  /** Puts the name beside its dot, on the side the search did not come from. */
  const label = (i, from) => {
    const [x, y] = at[i], room = 18 + tip.offsetWidth, right = x + room < w && (x < room || !(from >= 0) || at[from][0] <= x);
    tip.style.transform = `translate(${(right ? x + 14 : x - 14 - tip.offsetWidth).toFixed(1)}px, ${(y - tip.offsetHeight / 2).toFixed(1)}px)`;
  };
  const say = (name, more) => {
    tip.firstElementChild.textContent = name;
    tip.lastElementChild.textContent = more;
  };

  function draw() {
    if (!w) return; // not measured yet
    at = nodes.map(place);
    g.clearRect(0, 0, w, h);
    const dim = 1 - 0.55 * focus;
    // Four depths, each drawn in one go: near lines are a little brighter than far ones.
    for (let band = 0; band < 4; band++) stroke(`rgba(214, 204, 199, ${(0.07 + band * 0.055) * dim})`, 1, () => {
      for (const [a, b] of graph.links) if (Math.min(3, Math.floor(((at[a][2] + at[b][2]) / 2 + 1) * 2)) === band) line(at[a], at[b]);
    });
    at.forEach((p, i) => {
      g.fillStyle = `rgba(244, 239, 236, ${Math.max(0.12, 0.42 + p[2] * 0.4) * dim})`;
      square(p, 1.8 + nodes[i].near.length * 0.45 + p[2] * 0.8);
    });
    if (held >= 0 && focus > 0.01) {
      stroke(`rgba(255, 87, 26, ${focus})`, 1.25, () => nodes[held].near.forEach((k) => line(at[held], at[k])));
      g.fillStyle = `rgba(255, 87, 26, ${focus})`;
      nodes[held].near.forEach((k) => square(at[k], 4));
      square(at[held], 8);
    }
    // The search: an orange line that runs from dot to dot and ends at the answer.
    const age = clock - since, fade = hover >= 0 ? 0 : calm ? 1 : Math.min(1, Math.max(0, (HOLD - age) / 500));
    if (path.length > 1 && fade) {
      const legs = path.length - 1, t = calm ? legs : (1 - (1 - Math.min(1, age / DRAW)) ** 3) * legs;
      stroke(`rgba(255, 87, 26, ${fade})`, 1.5, () => {
        for (let i = 0; i < legs && t > i; i++) line(at[path[i]], at[path[i + 1]], Math.min(1, t - i));
      });
      g.fillStyle = `rgba(255, 87, 26, ${fade})`;
      path.forEach((n, i) => t >= i && square(at[n], i === legs && t > legs - 0.02 ? 8 : 4));
    }
    if (hover < 0) tip.classList.toggle("on", path.length > 1 && (calm || (age > DRAW * 0.8 && age < HOLD - 300)));
    const named = hover >= 0 ? hover : path.at(-1);
    if (named >= 0) label(named, hover >= 0 ? -1 : path.at(-2));
  }

  function start() {
    since = clock;
    const goal = goals[round++ % goals.length];
    // A route of three to five steps is long enough to see and short enough to follow.
    const starts = nodes.map((_, i) => i).filter((i) => i !== goal).sort(() => Math.random() - 0.5);
    path = starts.map((i) => route(i, goal)).find((p) => p.length > 3 && p.length < 7) ?? [];
    if (hover < 0) say(nodes[goal].name, "found by its links");
  }
  function tick(t) {
    const dt = Math.min(50, last ? t - last : 16) / 1000;
    last = t;
    if (hover < 0) clock += dt * 1000;
    focus += ((hover >= 0 ? 1 : 0) - focus) * (1 - Math.exp(-dt / 0.06));
    if (!drag) {
      // A throw slows down the way scrolling does, then settles into the drift.
      const rest = calm || hover >= 0 ? 0 : DRIFT;
      speed = rest + (speed - rest) * Math.exp(-dt / (hover >= 0 ? 0.12 : 0.5));
      if (Math.abs(speed - rest) < 0.002) speed = rest;
      turn += speed * dt;
    }
    if (!calm && clock - since > REST) start();
    draw();
    const resting = calm && !drag && Math.abs(speed) < 0.002 && Math.abs(focus - (hover >= 0 ? 1 : 0)) < 0.002;
    frame = resting ? 0 : requestAnimationFrame(tick);
  }
  function wake() {
    if (frame || !seen) return;
    last = 0;
    frame = requestAnimationFrame(tick);
  }

  // Pointing and turning.
  const point = (e) => {
    const box = canvas.getBoundingClientRect();
    return [e.clientX - box.left, e.clientY - box.top];
  };
  function find([x, y], reach) {
    let best = -1, least = reach;
    at.forEach((p, i) => {
      const d = Math.hypot(p[0] - x, p[1] - y) - p[2] * 4; // the nearer dot wins
      if (d < least) [best, least] = [i, d];
    });
    return best;
  }
  function look(i) {
    if (i === hover) return;
    hover = i;
    if (i >= 0) {
      held = i;
      const links = nodes[i].near.length;
      say(nodes[i].name, `${nodes[i].kind} · ${links} ${links === 1 ? "link" : "links"}`);
      tip.classList.add("on");
    } else if (path.length) say(nodes[path.at(-1)].name, "found by its links");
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
      if (e.pointerType === "mouse") look(find(point(e), 18));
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

  start();
  new ResizeObserver(() => {
    const dpr = Math.min(2, devicePixelRatio || 1);
    w = canvas.clientWidth;
    h = canvas.clientHeight;
    canvas.width = w * dpr;
    canvas.height = h * dpr;
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    R = Math.min(w, h) * 0.435;
    draw();
    wake();
  }).observe(canvas);
  new IntersectionObserver(([e]) => {
    seen = e.isIntersecting;
    if (seen) return wake();
    cancelAnimationFrame(frame);
    frame = 0;
  }).observe(canvas);
};
