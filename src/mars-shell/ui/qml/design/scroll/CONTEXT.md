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
