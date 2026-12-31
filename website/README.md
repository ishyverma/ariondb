# Website

A plain HTML, CSS and JavaScript page. There is nothing to build: open `index.html`, or upload this folder to any static host.

The answers in the demos come from ArionDB itself. To make them again after changing the examples:

```sh
../bindings/python/.venv/bin/python make_data.py     # answers
../bindings/python/.venv/bin/python make_speed.py    # the chart
../bindings/python/.venv/bin/python make_graph.py    # the graph at the top
```

`space.js` draws the graph at the top, with characters. `main.js` runs everything else. All motion can be paused on the page, and it stays still for visitors who ask their system for less motion.

Fonts, all under the SIL Open Font License: Geist, Geist Pixel and Geist Mono ([licence](fonts/OFL-Geist.txt)).

Scrolling: [Lenis](https://github.com/darkroomengineering/lenis), MIT licence, in `vendor/`.

The orange screens at the top and bottom are [Faulty Terminal](https://reactbits.dev/backgrounds/faulty-terminal) from React Bits by David Haz, changed to run without React. Computers without a graphics card, or where it runs slowly, get a still pattern instead. It has [its own licence](vendor/REACT-BITS-LICENSE) (MIT with the Commons Clause): fine to use as part of a website, but not to sell or pass on by itself.
