(() => {
  const data = window.ARION, speed = window.ARION_SPEED;
  const $ = (q, el = document) => el.querySelector(q);
  const $$ = (q, el = document) => [...el.querySelectorAll(q)];
  // Builds an element. Text is always set as text, never as HTML.
  const el = (tag, props = {}, ...kids) => {
    const e = Object.assign(document.createElement(tag), props);
    e.append(...kids);
    return e;
  };
  const svg = (tag, attrs, text = "") => {
    const e = document.createElementNS("http://www.w3.org/2000/svg", tag);
    for (const [k, v] of Object.entries(attrs)) e.setAttribute(k, v);
    e.textContent = text;
    return e;
  };
  const calm = matchMedia("(prefers-reduced-motion: reduce)").matches;

  // Scrolling with a little weight: the page follows the wheel and glides to a stop.
  // Touch screens keep their own scrolling, and so does anyone who asks for less motion.
  const scroll = calm || !window.Lenis ? null : new window.Lenis({ duration: 1.25, wheelMultiplier: 0.85, autoRaf: true });
  if (scroll) document.addEventListener("click", (e) => {
    const link = e.target.closest("a[href^='#']");
    // From the keyboard, or with a key held down, the browser's own jump is the right one.
    if (!link || !e.detail || e.metaKey || e.ctrlKey || e.shiftKey) return;
    const to = link.hash ? $(link.hash) : document.body;
    e.preventDefault();
    history.pushState(null, "", link.hash || location.pathname);
    const top = link.hash ? to.getBoundingClientRect().top + scrollY - 63 : 0;
    scroll.scrollTo(top, { onComplete: () => link.hash && (to.setAttribute("tabindex", "-1"), to.focus({ preventScroll: true })) });
  });

  /** Tabs with arrow keys, as the ARIA pattern asks. Returns a function that selects one. */
  function tabs(box, panel, buttons, pick) {
    buttons.forEach((b, i) => {
      b.type = "button";
      b.id = `${panel.id}-${i}`;
      b.setAttribute("role", "tab");
      b.setAttribute("aria-controls", panel.id);
      b.onclick = () => {
        box.parentElement.classList.remove("now");
        set(i, true);
      };
      b.onkeydown = (e) => {
        const by = { ArrowDown: 1, ArrowRight: 1, ArrowUp: -1, ArrowLeft: -1 }[e.key];
        const to = by ? (i + by + buttons.length) % buttons.length : { Home: 0, End: buttons.length - 1 }[e.key];
        if (to === undefined) return;
        e.preventDefault();
        box.parentElement.classList.add("now"); // no motion for the keyboard
        set(to, true);
        buttons[to].focus();
      };
    });
    box.append(...buttons);
    function set(i, byUser = false) {
      buttons.forEach((b, n) => {
        b.setAttribute("aria-selected", n === i);
        b.tabIndex = n === i ? 0 : -1;
      });
      panel.setAttribute("aria-labelledby", buttons[i].id);
      pick(i, byUser);
    }
    return set;
  }

  // The first heading decodes itself once. Each letter is only swapped for others of the same width, so nothing around them moves.
  const twins = {};
  const measure = () => {
    const pen = document.createElement("canvas").getContext("2d"), wide = {};
    pen.font = '100px "Geist Pixel Square"';
    for (let i = 33; i < 127; i++) (wide[Math.round(pen.measureText(String.fromCharCode(i)).width)] ||= []).push(String.fromCharCode(i));
    for (const same of Object.values(wide)) for (const c of same) twins[c] = same;
  };
  const decode = (e, wait = 0) => {
    if (calm) return;
    const text = e.textContent, time = 260 + text.length * 14;
    let from = 0, shown = -1;
    const next = (t) => {
      from ||= t + wait;
      const step = Math.floor((t - from) / 40);
      if (t - from >= time) return (e.textContent = text);
      if (step !== shown) {
        shown = step;
        const done = Math.max(0, (t - from) / time) * text.length;
        e.textContent = [...text].map((c, i) => (i < done || !twins[c] ? c : twins[c][(i * 7 + step * 3) % twins[c].length])).join("");
      }
      requestAnimationFrame(next);
    };
    requestAnimationFrame(next);
  };
  $("h1").setAttribute("aria-label", $("h1").textContent);
  document.fonts.load('20px "Geist Pixel Square"').then(() => {
    measure();
    $$("h1 span").forEach((s, i) => decode(s, i * 90));
  });

  // Parts appear once, when they first come into view.
  const watch = new IntersectionObserver((all) => all.forEach((e) => {
    if (!e.isIntersecting) return;
    e.target.classList.add("seen");
    watch.unobserve(e.target);
  }), { rootMargin: "0px 0px -12% 0px" });
  $$(".rise").forEach((e) => watch.observe(e));

  // Moving dots rest while they are off screen.
  const arrows = new IntersectionObserver((all) => all.forEach((e) => e.target.classList.toggle("off", !e.isIntersecting)));
  $$(".arrow").forEach((a) => arrows.observe(a));

  // The menu shows which part of the page you are in.
  const marks = new Map($$(".top nav a[href^='#']").map((a) => [$(a.hash), a]));
  const spy = new IntersectionObserver((all) => all.forEach((e) => {
    const a = marks.get(e.target);
    if (e.isIntersecting) a.setAttribute("aria-current", "true");
    else a.removeAttribute("aria-current");
  }), { rootMargin: "-45% 0px -55% 0px" });
  marks.forEach((_, s) => spy.observe(s));

  // The graph at the top. Its searches end at what is true on the last day.
  window.memorySpace($("#space"), data.days.at(-1).known.map((k) => data.days[k].text), window.ARION_GRAPH);

  // Use cases. Each one plays its three steps, then shows what ArionDB returned.
  const c = data.cases;
  const why = (h) => (h.path.length > 1 ? readPath(h.path) : h.words ? "same words" : "");
  /** ["Ledger", "<-owns", "Payments team"] reads "Payments team owns Ledger". */
  const readPath = ([a, rel, b]) => (rel.startsWith("<-") ? [b, rel.slice(2), a] : [a, rel, b]).join(" ").replaceAll("_", " ");
  /** Results as [text, note, the step that finds it]. */
  const lines = (hits) => hits.map((h) => [h.text.replace("\n\n", ": "), why(h), h.path.length > 1 ? 1 : 0]);
  const cases = [
    {
      name: "Support agent",
      question: "Who can approve Maya’s refund?",
      things: { maya: ["Maya", 20, 26], priya: ["Priya", 80, 26], refund: ["$900 refund", 20, 76], policy: ["Refund policy", 80, 76] },
      ties: [["maya", "refund", "asked for"], ["refund", "policy", "same topic"], ["maya", "priya", "reports to"]],
      steps: [
        ["Words", "“Maya” and “refund” match her request and the policy", ["maya", "refund", "policy"], [0, 1]],
        ["Relationships", "Maya reports to Priya, so a note about Priya counts too", ["priya"], [2]],
        ["Merge", "One list from the help center and Maya’s own memory", [], []],
      ],
      found: lines(c.support),
    },
    {
      name: "Personal assistant",
      question: "Where is Sam’s office?",
      things: { sam: ["Sam’s office", 22, 50], old: ["Shoreditch", 76, 24], now: ["King’s Cross", 76, 76] },
      ties: [["sam", "old", "before"], ["sam", "now", "now"]],
      steps: [
        ["Words", "Two memories mention Sam’s office", ["sam", "old", "now"], [0]],
        ["Time", "The newer one replaced the older one", [], [1], ["old"]],
        ["Answer", "Today’s fact comes back. The old one stays in history", [], []],
      ],
      found: [...c.assistant.map((h) => [h.text, "asked today", 1]), ...c.assistant_then.map((h) => [h.text, "asked about an earlier date", 2])],
    },
    {
      name: "Coding agent",
      question: "What does E42 mean?",
      things: { e42: ["Error E42", 18, 26], ledger: ["Ledger", 50, 74], team: ["Payments team", 82, 26], call: ["On call: Priya", 82, 80] },
      ties: [["e42", "ledger", "about"], ["team", "ledger", "owns"], ["team", "call", "about"]],
      steps: [
        ["Words", "The code E42 matches one runbook exactly", ["e42", "ledger"], [0]],
        ["Relationships", "The runbook is about the ledger, which the Payments team owns", ["team", "call"], [1, 2]],
        ["Merge", "The fix, and who to call if it fails", [], []],
      ],
      found: lines(c.code),
    },
    {
      name: "Team search",
      question: "Which band is a manager in?",
      things: { hana: ["Hana, HR", 20, 26], sam: ["Sam, engineer", 20, 76], file: ["salaries.csv", 78, 50] },
      ties: [["hana", "file", "may read"], ["sam", "file", "may not read"]],
      steps: [
        ["Who is asking", "Hana is in the group that may read the file", ["hana", "file"], [0]],
        ["Same question", "Sam asks too, but is not in that group", ["sam"], []],
        ["Answer", "The file is left out for Sam, as if it did not exist", [], []],
      ],
      found: [...c.hr.map((h) => [h.text, "for Hana", 0]), [c.not_hr.length ? c.not_hr[0].text : "Nothing", "for Sam", 1]],
    },
  ];
  {
    const panel = $("#case"), map = $(".map", panel), found = $(".found", panel), STEP = 1800;
    let playing = null, seen = false, current = 0, restart = null;

    /** Right-angled line from one box to another, in pixels so that it can be drawn at an even pace. */
    const line = (...ends) => {
      const [[x1, y1], [x2, y2]] = ends.map(([, x, y]) => [(x / 100) * map.clientWidth, (y / 100) * map.clientHeight]);
      return (x1 === x2 ? `M${x1} ${y1}V${y2}` : y1 === y2 ? `M${x1} ${y1}H${x2}` : `M${x1} ${y1}H${(x1 + x2) / 2}V${y2}H${x2}`);
    };
    let trace = () => {};
    function build(i) {
      const k = cases[i];
      const art = svg("svg", { "aria-hidden": "true" });
      const go = k.ties.map(([a, b]) => {
        const on = svg("path", { class: "go", pathLength: 1 }), under = svg("path", { class: "bg" });
        art.append(under, on);
        on.trace = () => [on, under].forEach((p) => p.setAttribute("d", line(k.things[a], k.things[b])));
        return on;
      });
      trace = () => go.forEach((p) => p.trace());
      trace();
      const rels = k.ties.map(([a, b, text]) => {
        const [, x1, y1] = k.things[a], [, x2, y2] = k.things[b];
        const r = el("span", { className: "rel", textContent: text });
        r.style.left = `${(x1 + x2) / 2}%`;
        r.style.top = `${(y1 + y2) / 2}%`;
        return r;
      });
      const things = Object.fromEntries(Object.entries(k.things).map(([id, [text, x, y]]) => {
        const t = el("span", { className: "thing", textContent: text });
        t.style.left = `${x}%`;
        t.style.top = `${y}%`;
        return [id, t];
      }));
      map.replaceChildren(art, ...rels, ...Object.values(things));
      $(".q", panel).textContent = k.question;
      const steps = k.steps.map(([name, text]) => el("li", {}, el("div", { className: "bar" }), el("b", { textContent: name }), text));
      $(".steps", panel).replaceChildren(...steps);
      // Until its step has run, a result is a row of squares, so the box is never empty.
      const results = k.found.map(([text, note]) => el("li", {}, el("b", { textContent: text }), el("span", { textContent: note })));
      $("ul", found).replaceChildren(...results);
      return (n) => {
        const [, , boxes, paths, faded = []] = k.steps[n];
        steps[n].classList.add("on");
        boxes.forEach((id) => things[id].classList.add("on"));
        paths.forEach((p) => go[p].classList.add("on"));
        faded.forEach((id) => things[id].classList.replace("on", "off"));
        results.forEach((li, i) => k.found[i][2] <= n && li.classList.add("on"));
        return steps[n].firstChild;
      };
    }
    function play(i) {
      playing?.cancel();
      playing = null;
      current = i;
      const light = build(i), count = cases[i].steps.length;
      getComputedStyle(map).height; // so that the first lines are drawn, not just shown
      if (calm) {
        for (let n = 0; n < count; n++) light(n).style.setProperty("--p", 1);
        return;
      }
      const next = (n) => {
        if (n === count) return;
        const bar = light(n);
        playing = bar.animate({ transform: ["scaleX(0)", "scaleX(1)"] }, { duration: STEP, pseudoElement: "::after" });
        playing.onfinish = () => {
          bar.style.setProperty("--p", 1);
          next(n + 1);
        };
        if (!seen) playing.pause();
      };
      restart = null;
      if (seen) next(0);
      else restart = () => next(0);
    }
    const select = tabs($(".menu"), panel, cases.map((k) => el("button", {}, k.name)), play);
    select(0);
    new ResizeObserver(() => trace()).observe(map);
    new IntersectionObserver(([e]) => {
      seen = e.isIntersecting;
      if (seen && restart) {
        const f = restart;
        restart = null;
        f();
      } else if (playing?.playState !== "finished") seen ? playing?.play() : playing?.pause();
    }, { threshold: 0.25 }).observe(panel);
  }

  // The chart. Drawn at its real size, so the text stays readable on a phone.
  const plot = $(".plot");
  let drawn = 0;
  const chart = () => {
    const W = plot.clientWidth, small = W < 620, H = small ? 230 : 300;
    if (!W || W === drawn) return;
    drawn = W;
    const L = 58, R = small ? 66 : 184, T = 14, B = 40, TOP = 0.22;
    const x = (n) => L + (n / 40000) * (W - L - R), y = (ms) => T + (1 - ms / TOP) * (H - T - B);
    const art = svg("svg", { viewBox: `0 0 ${W} ${H}`, role: "img", "aria-label": `Median recall time: ${speed.map((p) => `${p.median} ms at ${p.memories.toLocaleString("en")} memories`).join(", ")}.` });
    for (const ms of [0, 0.1, 0.2]) {
      art.append(svg("line", { class: "grid", x1: L, x2: W - R, y1: y(ms), y2: y(ms) }));
      art.append(svg("text", { x: L - 12, y: y(ms) + 5, "text-anchor": "end" }, ms ? `${ms} ms` : "0"));
    }
    for (const n of [0, 20000, 40000]) art.append(svg("text", { x: x(n), y: H - 12, "text-anchor": "middle" }, n.toLocaleString("en")));
    const draw = svg("g", { class: "draw" });
    for (const [key, color, width, name] of [["p95", "#8f837d", 1, "slowest 5%"], ["median", "#ff571a", 2, "typical"]]) {
      draw.append(svg("polyline", { points: speed.map((p) => `${x(p.memories)},${y(p[key])}`).join(" "), fill: "none", stroke: color, "stroke-width": width, "stroke-linejoin": "miter" }));
      const end = speed.at(-1);
      draw.append(svg("rect", { x: x(end.memories) - 3.5, y: y(end[key]) - 3.5, width: 7, height: 7, fill: color }));
      draw.append(svg("text", { class: key === "median" ? "end" : "", x: x(end.memories) + 14, y: y(end[key]) + 5 }, small ? `${end[key].toFixed(2)}` : `${end[key].toFixed(2)} ms, ${name}`));
    }
    art.append(draw);
    plot.replaceChildren(art);
  };
  chart();
  new ResizeObserver(chart).observe(plot);

  // Comparison.
  {
    const kinds = [
      ["Vector database", "A vector database alone", [
        ["Old and new look equally good", "Both match, so your agent may repeat the old one", "The current fact wins", "Corrections replace, and history stays"],
        ["Only what is similar", "A note about Maya’s manager does not look like a question about Maya", "Also what is connected", "Links are followed, and the path is shown"],
        ["Deleted data can linger", "Copies may stay in files until they are cleaned up", "The key is destroyed", "What was stored under it cannot be read"],
      ]],
      ["Hosted memory", "A hosted service, such as HydraDB", [
        ["Runs on their servers", "Nothing to install or look after", "Runs in your app", "Works offline, and data stays in your folder"],
        ["Built for very large data", "Many machines can share it", "Built for one process", "Each user’s memories must fit in RAM"],
        ["Ready for production", "Support, and published accuracy scores", "Experimental", "Tested on finding the right chat, not yet on answers"],
      ]],
    ];
    const box = $(".pill"), row = el("div"), over = el("div", { className: "copy-of" }, ...kinds.map((k) => el("span", { textContent: k[0] })));
    over.setAttribute("aria-hidden", "true");
    const buttons = kinds.map((k) => el("button", { textContent: k[0] }));
    box.append(row, over);
    let at = 0;
    const clip = () => {
      const b = buttons[at], all = row.offsetWidth;
      over.style.clipPath = `inset(0 ${all - b.offsetLeft - b.offsetWidth + row.offsetLeft}px 0 ${b.offsetLeft - row.offsetLeft}px)`;
    };
    tabs(row, $("#versus"), buttons, (i) => {
      at = i;
      const [, head, rows] = kinds[i];
      const side = (a, b) => el("div", {}, el("b", { textContent: a }), el("p", { textContent: b }));
      $("#versus").replaceChildren(el("div", { className: "rows" }, el("div", {}, el("span", { textContent: head }), el("span", { textContent: "ArionDB" })), ...rows.map(([a, b, x, y]) => el("div", {}, side(a, b), side(x, y)))));
      clip();
    })(0);
    new ResizeObserver(clip).observe(row);
  }

  // Forgetting.
  {
    const vault = $(".vault"), button = $("#forget-button"), facts = data.days.map((d) => d.text), r = data.receipt;
    const noise = (n) => Array.from(crypto.getRandomValues(new Uint8Array(n)), (b) => b.toString(16).padStart(2, "0")).join(" ");
    const rows = facts.map((t) => el("li", { textContent: t }));
    $(".facts").append(...rows);
    const when = new Date(r.forgotten_at).toISOString().replace("T", " ").slice(0, 16);
    const states = [["Key", "in use", "destroyed"], ["Asking for it", `finds ${facts.length} memories`, data.gone], ["Forgotten", "no", when], ["Receipt", "none yet", `valid, ${r.commitment}`]];
    const values = states.map(([, before]) => el("dd", { textContent: before }));
    $(".receipt").append(...states.flatMap(([name], i) => [el("dt", { textContent: name }), values[i]]));
    let gone = false, timers = [];
    button.onclick = () => {
      gone = !gone;
      timers.forEach(clearTimeout);
      timers = [];
      button.textContent = gone ? "Show it again" : "Forget this customer";
      vault.classList.toggle("gone", gone);
      rows.forEach((row, i) => {
        row.textContent = gone ? noise(18) : facts[i];
        row.toggleAttribute("aria-hidden", gone);
        if (gone && !calm) for (let k = 1; k < 9; k++) timers.push(setTimeout(() => (row.textContent = noise(18)), k * 50 + i * 30));
      });
      values.forEach((dd, i) => {
        dd.classList.add("swap");
        timers.push(setTimeout(() => {
          dd.textContent = dd.title = states[i][gone ? 2 : 1];
          dd.classList.remove("swap");
        }, gone && !calm ? 450 + i * 70 : 0));
      });
      $("#forget-status").textContent = gone ? "The memories are unreadable. The receipt is valid." : "The example is back.";
    };
  }

  // Code in each language.
  const code = {
    Install: `# Get the code. You need Rust 1.89+, uv, Node 20+ and Go 1.22+
git clone https://github.com/ishyverma/ariondb
cd ariondb

# Build it and run the tests
scripts/test-bindings.sh

# Try the first example
bindings/python/.venv/bin/python examples/quickstart.py`,
    Python: `import ariondb

with ariondb.open("./memory.arion", "a long passphrase") as db:
    db.add_file("docs", "handbook.pdf", readers=["*"])
    plan = db.remember("ana", "Ana is on the monthly plan.")

    hits = db.recall(["docs", "ana"], "Which plan?", principals=["ana"])
    print(db.prompt("Which plan?", hits))  # ready for your model

    db.remember("ana", "Ana is on the annual plan.", replaces=plan)
    receipt = db.forget_scope("ana")`,
    TypeScript: `import { Db } from "ariondb";

const db = await Db.open("./memory.arion", "a long passphrase");
await db.addFile("docs", "handbook.pdf", { readers: ["*"] });
const plan = await db.remember("ana", "Ana is on the monthly plan.");

const ask = { text: "Which plan?", principals: ["ana"] };
const hits = await db.recall(["docs", "ana"], ask);
console.log(await db.prompt("Which plan?", hits)); // ready for your model

await db.remember("ana", { text: "Ana is on the annual plan.", replaces: plan });
const receipt = await db.forgetScope("ana");
await db.close();`,
    Go: `// Errors are left out to keep this short.
db, _ := ariondb.Open("./memory.arion", "a long passphrase", nil)
defer db.Close()

db.AddFile("docs", "handbook.pdf", ariondb.NewDocument{Readers: []string{"*"}})
plan, _ := db.Remember("ana", ariondb.NewMemory{Text: "Ana is on the monthly plan."})

ask := ariondb.Query{View: ariondb.As("ana"), Text: "Which plan?"}
hits, _ := db.RecallAcross([]string{"docs", "ana"}, ask)
prompt, _ := db.Prompt("Which plan?", hits) // ready for your model

db.Remember("ana", ariondb.NewMemory{Text: "Ana is on the annual plan.", Replaces: plan})
receipt, _ := db.ForgetScope("ana")`,
    "Command line": `export ARION_KEY="a long passphrase"

arion add docs handbook.pdf --reader "*"
arion remember ana "Ana is on the monthly plan."

arion recall ana "Which plan?" --also docs

arion remember ana "Ana is on the annual plan." --replaces 1
arion forget ana --yes > receipt.json  # cannot be undone`,
  };
  {
    const TOKENS = /(?<note>(?<=^|\s)(?:#|\/\/).*)|(?<text>"[^"]*")|(?<word>\b(?:import|from|with|as|const|await|defer|return|export|git|cd|arion)\b)|(?<call>\b[A-Za-z_]+(?=\())/g;
    /** One line of code, with its parts coloured. The line break stays in the text, so copying gives the plain code. */
    const paint = (line) => {
      const out = el("span", { className: "ln" });
      let from = 0;
      for (const m of line.matchAll(TOKENS)) {
        const [kind] = Object.entries(m.groups).find(([, v]) => v !== undefined);
        out.append(line.slice(from, m.index), el("span", { className: `t-${kind}`, textContent: m[0] }));
        from = m.index + m[0].length;
      }
      out.append(line.slice(from) + "\n");
      return out;
    };
    const box = $(".langs"), mark = $("i", box), buttons = Object.keys(code).map((k) => el("button", { textContent: k }));
    let at = 0;
    const slide = () => (mark.style.transform = `translateX(${buttons[at].offsetLeft}px) scaleX(${buttons[at].offsetWidth})`);
    const sheet = $("#snippet"), section = $("#start"), count = (text) => text.split("\n").length;
    tabs(box, sheet, buttons, (i, byUser) => {
      const before = sheet.offsetHeight;
      at = i;
      slide();
      $("code", sheet).replaceChildren(...Object.values(code)[i].split("\n").map(paint));
      sheet.scrollLeft = 0;
      // The window fits its code. It glides to the new height, except for the keyboard.
      if (byUser && !calm && !box.parentElement.classList.contains("now")) {
        sheet.animate({ height: [`${before}px`, `${sheet.offsetHeight}px`] }, { duration: 250, easing: "cubic-bezier(.22, 1, .36, 1)" });
      }
    })(0);
    // The section keeps room for the longest code, so the page below stays where it is.
    const longest = Math.max(...Object.values(code).map(count));
    let wide = 0;
    const reserve = () => {
      slide();
      if (section.clientWidth === wide) return;
      wide = section.clientWidth;
      section.style.minHeight = "";
      const spare = longest - count(Object.values(code)[at]);
      section.style.minHeight = `${section.offsetHeight + spare * parseFloat(getComputedStyle(sheet).lineHeight)}px`;
    };
    reserve();
    new ResizeObserver(reserve).observe(section);
    new ResizeObserver(slide).observe(box);
    document.fonts.ready.then(() => {
      wide = 0;
      reserve();
    });
  }

  // The setup prompt: copy it, or open it in a chat.
  {
    const text = $("#prompt").textContent.trim(), more = $(".more"), command = $(".command"), status = $("#copied");
    const open = (yes) => more.setAttribute("aria-expanded", yes);
    $$("[data-ask]").forEach((a) => (a.href = a.dataset.ask + encodeURIComponent(text)));
    more.onclick = () => open(more.getAttribute("aria-expanded") !== "true");
    document.addEventListener("pointerdown", (e) => e.target.closest(".setup") || open(false));
    document.addEventListener("keydown", (e) => {
      if (e.key !== "Escape" || more.getAttribute("aria-expanded") !== "true") return;
      open(false);
      more.focus();
    });
    $(".menu-box").onclick = (e) => e.target.closest("a") && open(false);
    let back = 0;
    command.onclick = async () => {
      clearTimeout(back);
      let done = true;
      try {
        await navigator.clipboard.writeText(text);
      } catch {
        done = false;
      }
      command.classList.toggle("done", done);
      status.textContent = done ? "Prompt copied" : "The browser did not allow copying";
      back = setTimeout(() => {
        command.classList.remove("done");
        status.textContent = "";
      }, 2000);
    };
  }

  {
    const b = $(".copy"), status = $("#code-copied");
    let back = 0;
    b.onclick = async () => {
      clearTimeout(back);
      let done = true;
      try {
        await navigator.clipboard.writeText($(b.dataset.copy).textContent.trim());
      } catch {
        done = false;
      }
      b.classList.toggle("done", done);
      status.textContent = done ? "Code copied" : "The browser did not allow copying";
      back = setTimeout(() => {
        b.classList.remove("done");
        status.textContent = "";
      }, 2000);
    };
  }

  // The orange screens at both ends of the page. Without a graphics card they show a still pattern.
  const CELL = 18; // pixels
  $$(".screen").forEach((box) => {
    const { clientWidth: w, clientHeight: h } = box, narrow = Math.min(1, w / h / 1.5);
    const live = window.FaultyTerminal?.(box, {
      tint: "#ff571a", scale: 1.2, gridMul: [w / narrow / (18 * CELL), h / (18 * CELL)], digitSize: 1.3, timeScale: 0.2, scanlineIntensity: 0.4,
      curvature: 0.06, brightness: 0.5, mouseStrength: 0.15, flickerAmount: 0, clickEffect: "none", dpr: 1, pause: calm,
    });
    box.classList.toggle("plain", !live);
  });
})();
