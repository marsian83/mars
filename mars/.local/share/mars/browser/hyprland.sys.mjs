// What only the window manager can do for a browser on Wayland: place its windows, or bring one forward.

import { UnixSocket, runtimeFile } from "resource://mars/unix-socket.sys.mjs";

const RUNNING = Services.env.get("HYPRLAND_INSTANCE_SIGNATURE");

// Whether it is there to ask.
export const isOnHyprland = Boolean(RUNNING);

// listener as for UnixSocket: heard(text) and closed()
export function askHyprland(words, listener) {
  const asking = new UnixSocket(runtimeFile("hypr", RUNNING, ".socket.sock"), listener);
  asking.send(`eval ${words}`);
  return asking;
}

// heard(line) with each thing that happens there from now on, "name>>what"; closed() as for UnixSocket
export function hearHyprland({ heard, closed }) {
  let rest = "";
  return new UnixSocket(runtimeFile("hypr", RUNNING, ".socket2.sock"), {
    heard(text) {
      const lines = (rest + text).split("\n");
      rest = lines.pop();
      lines.forEach(line => heard(line));
    },
    closed,
  });
}
