// The picture at the top: five layers of memories, one per day, drawn on a canvas.
// window.memorySpace(root, days) returns { show(day), pause(yes) }.
window.memorySpace = (root, days) => {
  const canvas = root.querySelector("canvas"), g = canvas.getContext("2d"), labels = root.querySelector(".labels");
  const calm = matchMedia("(prefers-reduced-motion: reduce)").matches;
  // Same picture on every visit.
  let seed = 11;
  const random = () => ((seed = (seed * 16807) % 2147483647) - 1) / 2147483646;

  const PER_LAYER = 46;
  const nodes = [], links = [];
  days.forEach((_, layer) => {
    // Node 0 of a layer is the day's memory. It sits at the right edge, next to its label.
    for (let i = 0; i < PER_LAYER; i++) {
      const a = random() * Math.PI * 2, r = Math.sqrt(random()) * 0.96;
      nodes.push({ layer, key: i === 0, x: i ? Math.cos(a) * r : 1, z: i ? Math.sin(a) * r : 0, size: 1.2 + random() * 1.7, near: [] });
    }
  });
  const join = (a, b) => {
    if (a === b || nodes[a].near.includes(b)) return;
    nodes[a].near.push(b);
    nodes[b].near.push(a);
    links.push([a, b]);
  };
  const far = (a, b) => Math.hypot(nodes[a].x - nodes[b].x, nodes[a].z - nodes[b].z);
  nodes.forEach((n, i) => {
    const layer = [...Array(PER_LAYER).keys()].map((k) => n.layer * PER_LAYER + k).sort((a, b) => far(i, a) - far(i, b));
    layer.slice(1, n.key ? 4 : 3).forEach((k) => join(i, k));
    if (n.layer && i % 5 === 2) {
      const below = [...Array(PER_LAYER - 1).keys()].map((k) => (n.layer - 1) * PER_LAYER + k + 1);
      join(i, below.sort((a, b) => far(i, a) - far(i, b))[0]);
    }
  });
  /** Shortest way through the graph, as a list of nodes. */
  const route = (from, to) => {
    const came = new Map([[from, -1]]), queue = [from];
    for (const n of queue) for (const m of nodes[n].near) if (!came.has(m)) came.set(m, n), queue.push(m);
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

  // Every layer eases towards its state, so a change can be interrupted at any point.
  const layers = days.map(() => ({ here: 0, lit: 0, toHere: 0, toLit: 0 }));
  let now = days.length - 1, path = [], since = 0, turn = 0, lean = 0, toLean = 0, clock = 0, last = 0;
  let paused = calm, seen = true, frame = 0, w = 0, h = 0;

  const smooth = (t) => t * t * (3 - 2 * t);
  function draw() {
    const wide = w > 460, R = Math.min(w * (wide ? 0.335 : 0.28), h * 0.42), gap = h * 0.158, cx = w * (wide ? 0.355 : 0.3), cy = h * 0.815;
    const s = Math.sin(turn + lean), c = Math.cos(turn + lean);
    const at = nodes.map((n) => {
      const l = layers[n.layer], x = n.x * c - n.z * s, z = n.x * s + n.z * c, p = 1 + z * 0.1;
      return [cx + x * R * p, cy - n.layer * gap + z * R * 0.36 - (1 - l.here) * gap * 0.45, z];
    });
    g.clearRect(0, 0, w, h);
    // Each day is a thin sheet, oldest at the bottom.
    layers.forEach((l, i) => {
      if (l.here < 0.02) return;
      const y = cy - i * gap - (1 - l.here) * gap * 0.45;
      g.beginPath();
      g.ellipse(cx, y, R * 1.06, R * 0.385, 0, 0, 7);
      g.fillStyle = `rgba(${mix(l.lit)}, ${l.here * (0.035 + l.lit * 0.075)})`;
      g.fill();
      g.strokeStyle = `rgba(${mix(l.lit)}, ${l.here * (0.14 + l.lit * 0.3)})`;
      g.lineWidth = 1;
      g.stroke();
    });
    for (const [a, b] of links) {
      const la = layers[nodes[a].layer], lb = layers[nodes[b].layer], here = Math.min(la.here, lb.here);
      if (here < 0.02) continue;
      const lit = Math.min(la.lit, lb.lit), front = 0.6 + (at[a][2] + at[b][2]) * 0.2;
      g.strokeStyle = `rgba(${mix(lit)}, ${here * front * (0.24 + lit * 0.42)})`;
      g.lineWidth = 1;
      g.beginPath();
      g.moveTo(at[a][0], at[a][1]);
      g.lineTo(at[b][0], at[b][1]);
      g.stroke();
    }
    nodes.forEach((n, i) => {
      const l = layers[n.layer];
      if (l.here < 0.02) return;
      const front = 0.75 + at[i][2] * 0.25;
      g.fillStyle = `rgba(${mix(l.lit)}, ${l.here * front * (0.5 + l.lit * 0.5)})`;
      g.beginPath();
      g.arc(at[i][0], at[i][1], n.key ? 5 : n.size, 0, 7);
      g.fill();
    });
    // The search: a bright line that runs through the graph to today's memory.
    if (!calm && path.length > 1) {
      const t = ((clock - since) / 1700) * (path.length + 1.5), legs = path.length - 1;
      for (let i = 0; i < legs; i++) {
        const from = Math.max(0, Math.min(1, t - i - 1.8)), to = Math.min(1, t - i);
        if (to <= 0 || from >= 1) continue;
        const [x1, y1] = at[path[i]], [x2, y2] = at[path[i + 1]];
        g.strokeStyle = "#d9f6fd";
        g.lineWidth = 2;
        g.beginPath();
        g.moveTo(x1 + (x2 - x1) * smooth(from), y1 + (y2 - y1) * smooth(from));
        g.lineTo(x1 + (x2 - x1) * smooth(to), y1 + (y2 - y1) * smooth(to));
        g.stroke();
      }
      const ring = (t - legs) / 1.8;
      if (ring > 0 && ring < 1) {
        const [x, y] = at[path[legs]];
        g.strokeStyle = `rgba(217, 246, 253, ${1 - ring})`;
        g.lineWidth = 1.5;
        g.beginPath();
        g.arc(x, y, 5 + ring * 16, 0, 7);
        g.stroke();
      }
    }
    tags.forEach((li, i) => {
      const [x, y] = at[i * PER_LAYER];
      li.style.transform = `translate(${x.toFixed(1)}px, ${y.toFixed(1)}px) translateY(-50%)`;
    });
  }
  const mix = (lit) => [110 - 90 * lit, 145 + 20 * lit, 162 + 34 * lit].map(Math.round).join(",");

  function tick(t) {
    const dt = Math.min(50, t - last || 16);
    last = t;
    clock += dt;
    const k = 1 - Math.exp(-dt / 170);
    for (const l of layers) {
      l.here += (l.toHere - l.here) * k;
      l.lit += (l.toLit - l.lit) * k;
    }
    lean += (toLean - lean) * (1 - Math.exp(-dt / 260));
    turn = Math.sin(clock / 5200) * 0.3;
    if (clock - since > 4200) start();
    draw();
    frame = requestAnimationFrame(tick);
  }
  function start() {
    since = clock;
    const from = 1 + Math.floor(random() * (PER_LAYER - 1));
    path = route(from, now * PER_LAYER);
  }
  function run() {
    cancelAnimationFrame(frame);
    last = 0;
    if (seen && !paused) frame = requestAnimationFrame(tick);
  }
  /** One finished picture, for when nothing moves. */
  function settle() {
    for (const l of layers) (l.here = l.toHere), (l.lit = l.toLit);
    path = [];
    draw();
  }

  new ResizeObserver(() => {
    const dpr = Math.min(2, devicePixelRatio || 1);
    w = canvas.clientWidth;
    h = canvas.clientHeight;
    canvas.width = w * dpr;
    canvas.height = h * dpr;
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    draw();
  }).observe(canvas);
  new IntersectionObserver(([e]) => { seen = e.isIntersecting; run(); }).observe(canvas);
  if (matchMedia("(hover: hover) and (pointer: fine)").matches && !calm) {
    canvas.addEventListener("pointermove", (e) => (toLean = (e.offsetX / w - 0.5) * 0.5));
    canvas.addEventListener("pointerleave", () => (toLean = 0));
  }

  return {
    show(day) {
      now = day;
      const known = days[day].known;
      layers.forEach((l, i) => {
        l.toHere = i <= day ? 1 : 0;
        l.toLit = known.includes(i) ? 1 : 0;
        tags[i].className = i > day ? "later" : l.toLit ? "" : "old";
        tags[i].toggleAttribute("aria-hidden", i > day);
      });
      start();
      if (paused) settle();
    },
    pause(yes) {
      paused = yes || calm;
      run();
      if (paused) settle();
    },
  };
};
