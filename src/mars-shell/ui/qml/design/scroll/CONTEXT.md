# Marquee

- It is not on the frame clock: constant speed reads as text moving past (a spring
  wouldn't). It steps whole device pixels on a timer (~45 a second at scale 1.6), timed from the
  clock, and only while running and on screen.
- A text gets two passes each time it is new or comes on screen, then rests until hovered. A title
  that never rested kept the bar and the compositor drawing for as long as music played. A pointer
  only crossing it starts nothing (`hoverMs`): a pass once begun runs to its end, 12 s or more.
- The shader moves the line, never an item inside the layer: a layer whose content changes makes Qt
  draw a second, nearly empty frame for each step.
- Its owner says when it is `hovered`. A hover handler of its own took the hover from the bar
  button's mouse area, which lies under the title: no highlight, no pass.

# RowsInView

- A long list inside a page's `ScrollBox`, under other rows: a `ListView` would need the page's
  scrolling for itself. It is as tall as all rows and makes only those in view and a few more. The
  row for index `i` is always the one numbered `i % made`, so scrolling by one row changes one row.
  Rows are only ever added, so typing in a search doesn't remake any.
- Every row must be `rowHeight` tall (`seam` is the line between two). The owner's delegate asks
  `indexIn(index)` and `topAt(...)`, and hides itself at -1.
- It is one stop for the Tab key and holds the focus itself (`cursor`): rows come and go, so a row
  can't. The delegate's own controls would not be reachable by key: use it for rows that only open.
