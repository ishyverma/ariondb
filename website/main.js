(() => {
  const data = window.ARION;
  const $ = (q, el = document) => el.querySelector(q);
  // Builds an element. Text is always set as text, never as HTML.
  const el = (tag, props = {}, ...kids) => {
    const e = Object.assign(document.createElement(tag), props);
    e.append(...kids);
    return e;
  };
  const still = matchMedia("(prefers-reduced-motion: reduce)");

  /** Buttons of which exactly one is pressed. */
  function choices(box, names, pick, start) {
    const all = names.map((name, i) => {
      const b = el("button", { type: "button", textContent: name });
      b.onclick = () => set(i);
      return b;
    });
    box.append(...all);
    function set(i) {
      all.forEach((b, n) => b.setAttribute("aria-pressed", n === i));
      pick(i);
    }
    set(start);
  }

  /** Tabs with arrow keys, as the ARIA pattern asks. */
  function tabs(box, panel, names, pick) {
    const all = names.map((name, i) => {
      const b = el("button", { type: "button", textContent: name, id: `${panel.id}-${i}` });
      b.setAttribute("role", "tab");
      b.setAttribute("aria-controls", panel.id);
      b.onclick = () => set(i);
      b.onkeydown = (e) => {
        const by = { ArrowDown: 1, ArrowRight: 1, ArrowUp: -1, ArrowLeft: -1 }[e.key];
        const to = by ? (i + by + all.length) % all.length : { Home: 0, End: all.length - 1 }[e.key];
        if (to === undefined) return;
        e.preventDefault();
        set(to);
        all[to].focus();
      };
      return b;
    });
    box.append(...all);
    function set(i) {
      all.forEach((b, n) => {
        b.setAttribute("aria-selected", n === i);
        b.tabIndex = n === i ? 0 : -1;
      });
      panel.setAttribute("aria-labelledby", all[i].id);
      pick(i);
    }
    set(0);
  }

  // The stack of memories.
  {
    const root = $("#stack"), svg = $("svg", root), list = $(".labels", root);
    const GAP = 58, HIGH = 400, top = (i) => 306 - i * GAP;
    const plates = data.days.map((d, i) => {
      const g = document.createElementNS("http://www.w3.org/2000/svg", "g");
      const y = top(i);
      g.innerHTML =
        `<path class="l" d="M10 ${y}l160 76v14l-160-76z"/><path class="r" d="M330 ${y}l-160 76v14l160-76z"/>` +
        `<path class="t" d="M170 ${y - 76}l160 76-160 76-160-76z"/>`;
      svg.append(g);
      const label = el("li", {}, el("span", { textContent: d.day }), el("b", { textContent: d.text }));
      label.style.top = `${((y + 8) / HIGH) * 100}%`;
      return [g, label];
    });
    // Newest first in the picture, oldest first for reading.
    list.append(...plates.map((p) => p[1]));
    const long = { Mon: "Monday", Tue: "Tuesday", Wed: "Wednesday", Thu: "Thursday", Fri: "Friday" };
    choices($(".choices", root), data.days.map((d) => d.day), (now) => {
      const known = data.days[now].known;
      plates.forEach(([g, label], i) => {
        const state = i > now ? "later" : known.includes(i) ? "" : "old";
        g.setAttribute("class", `plate ${state}`);
        label.className = state;
        label.toggleAttribute("aria-hidden", i > now);
      });
      $(".sr", root).textContent = `On ${long[data.days[now].day]} the agent knew: ${known.map((i) => data.days[i].text).join("; ")}.`;
    }, data.days.length - 1);
  }

  // Questions and the reasons for each answer.
  tabs($(".tabs"), $("#answer"), data.asks.map((a) => a.question), (i) => {
    $("#answer").replaceChildren(el("ul", {}, ...data.asks[i].hits.map((h) => {
      const why = el("p", { className: "why" });
      if (h.words) why.append(el("b", { textContent: "Same words" }));
      if (h.path.length > 1) why.append(el("b", { textContent: "Connected" }), el("i", { textContent: h.path.join(" ").replaceAll("_", " ") }));
      why.append(el("span", {}, "from ", el("code", { textContent: h.scope })));
      return el("li", {}, el("p", { className: "fact", textContent: h.text.replace("\n\n", ": ") }), why);
    })));
  });

  // Two people, one question.
  choices($(".switch .choices"), data.people.map((p) => p.name), (i) => {
    const p = data.people[i];
    const rows = p.hits.flatMap((h) => h.split("\n\n"));
    $(".desk").replaceChildren(
      el("p", { className: "q", textContent: "Which band is a manager in?" }),
      el("div", { className: "a" }, ...(rows.length ? rows.map((r) => el("p", { textContent: r })) : [el("p", { textContent: "No results" })])),
      el("div", { className: "files" }, "Files this person can see", el("ul", {}, ...p.files.map((f) => el("li", {}, el("code", { textContent: f }))))),
    );
  }, 0);

  // Forgetting.
  {
    const vault = $(".vault"), list = $(".facts"), button = $("#forget-button"), receipt = $(".receipt");
    const facts = data.days.map((d) => d.text);
    const noise = (n) => Array.from(crypto.getRandomValues(new Uint8Array(n)), (b) => b.toString(16).padStart(2, "0")).join(" ");
    const rows = facts.map((t) => el("li", { textContent: t }));
    list.append(...rows);
    const r = data.receipt;
    const shown = [["Receipt", "valid"], ["Forgotten", new Date(r.forgotten_at).toISOString().replace("T", " ").slice(0, 19)], ["Commitment", r.commitment], ["Asking again", data.gone]];
    receipt.append(...shown.flatMap(([k, v]) => [el("dt", { textContent: k }), el("dd", { textContent: v, title: v })]));
    let gone = false, timers = [];
    button.onclick = () => {
      gone = !gone;
      timers.forEach(clearTimeout);
      button.textContent = gone ? "Show the example again" : "Forget this customer";
      vault.classList.toggle("gone", gone);
      receipt.hidden = !gone;
      rows.forEach((row, i) => {
        row.textContent = gone ? noise(18) : facts[i];
        row.toggleAttribute("aria-hidden", gone);
        if (gone && !still.matches) for (let k = 1; k < 7; k++) timers.push(setTimeout(() => (row.textContent = noise(18)), k * 55 + i * 20));
      });
      $("#forget-status").textContent = gone ? "The memories are unreadable. The receipt is valid." : "The example is back.";
    };
  }

  // Code in each language.
  const code = {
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
  tabs($(".langs"), $("#snippet"), Object.keys(code), (i) => {
    const parts = Object.values(code)[i].split(/((?:^|\s)(?:#|\/\/) .*)/m);
    $("#snippet code").replaceChildren(...parts.map((t, n) => (n % 2 ? el("em", { textContent: t }) : t)));
  });

  document.querySelectorAll("[data-copy]").forEach((b) => {
    b.onclick = async () => {
      const from = $(b.dataset.copy);
      try {
        await navigator.clipboard.writeText(from.textContent.trim());
        b.textContent = "Copied";
      } catch {
        getSelection().selectAllChildren(from);
        b.textContent = "Press copy";
      }
      setTimeout(() => (b.textContent = "Copy"), 1800);
    };
  });
})();
