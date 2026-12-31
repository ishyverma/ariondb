# Website

A plain HTML, CSS and JavaScript page. There is nothing to build: open `index.html`, or upload this folder to any static host.

The answers in the demos come from ArionDB itself. To make them again after changing the examples:

```sh
../bindings/python/.venv/bin/python make_data.py     # answers
../bindings/python/.venv/bin/python make_speed.py    # the chart
../bindings/python/.venv/bin/python make_graph.py    # the graph at the top
```

`space.js` draws the graph at the top. `main.js` runs everything else. All motion can be paused on the page, and it stays still for visitors who ask their system for less motion.

Fonts, all under the SIL Open Font License: Instrument Sans ([licence](fonts/OFL.txt)), Geist Pixel and Geist Mono ([licence](fonts/OFL-Geist.txt)).

Scrolling: [Lenis](https://github.com/darkroomengineering/lenis), MIT licence, in `vendor/`.
