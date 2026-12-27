# switcher

What the shell draws while Alt+Tab is held (INTERFACE 3.1y3). Who is listed, the order, which one is
picked and when it ends are all decided in `hypr/.config/hypr/switcher.lua`, so Alt+Tab works with
this core stopped; this only adds what the shell needs to draw them.

- The windows come in the order of the Lua's `show` line, not of `j/clients`, and a closed one brings
  a whole new `show` line. The Lua counts places, the topic names the window, so a window that went
  between the two can't shift the choice.
- Lines are read to the end of a burst before anything is published: an `end` that is already waiting
  behind its `show` must not flash the switcher.
- The windows stay in the topic after it closes, so the shell can fade out what it drew.
- `End` on connect and on a config reload: both lose whatever was open.
- Hyprland gets a second to answer here, not the usual half: on a busy machine a slow answer is still
  worth drawing. With none, the keys go on without a picture, and the places still count in the new list.
- The Lua lists at most 64 windows: Hyprland cuts an event at 1024 bytes.
