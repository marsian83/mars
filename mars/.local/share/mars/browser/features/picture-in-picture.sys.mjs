// Picture-in-picture: seven faults of the browser's own player.
//
//  - A video that hasn't loaded has no size yet, and the browser works out the player's from it:
//    0 / 0. With a player's size remembered from before that gives a window thousands of pixels
//    tall, past what a graphics chip draws. Such a video counts as 16:9 until it has a size.
//  - A player never follows its video to another shape: a Wayland window can't resize itself.
//    Hyprland does it (hypr/picture-in-picture.lua, which places and sizes every player).
//  - The speed and subtitle panels close only on a click elsewhere in the player, and keep the
//    controls over the video until then. They close once the pointer has left the player.
//  - The window is titled in the browser's language, and its title is all that tells Hyprland it
//    is a player: a German one was tiled as any window. Every player gets the English title.
//  - The player of a video that hasn't played yet is black, while the page shows a picture for
//    it. The page's part (picture-in-picture-page.sys.mjs) finds that picture, and it is over the
//    video until it plays.
//  - It doesn't know a shortcut someone chose for picture-in-picture themselves.
//  - One that opens by itself takes the keyboard from the tab someone went to: Hyprland focuses a
//    new window, whatever the browser asks for.

import { inEveryPage } from "resource://mars/pages.sys.mjs";
import { UnixSocket, runtimeFile } from "resource://mars/unix-socket.sys.mjs";

const { PictureInPicture } = ChromeUtils.importESModule(
  "moz-src:///toolkit/components/pictureinpicture/PictureInPicture.sys.mjs"
);

const { setTimeout } = ChromeUtils.importESModule("resource://gre/modules/Timer.sys.mjs");

const ANSWER_MS = 300;
const USUAL_SIZE = { videoWidth: 1280, videoHeight: 720 };
const LEFT_FOR_MS = 600;
const PLAYER = "chrome://global/content/pictureinpicture/player.xhtml";
const PLAYER_TITLE = "Picture-in-Picture";
// each button opens the panel beside it, and closes it again
const PANELS = { playbackRate: "playbackRateSettings", "closed-caption": "settings" };

const HYPRLAND = Services.env.get("HYPRLAND_INSTANCE_SIGNATURE");
const REPLACED = [
  "fitToScreen",
  "handlePictureInPictureRequest",
  "openPipWindow",
  "resizePictureInPictureWindow",
];
// a video changes size with its quality, and hardly ever changes shape
const SAME_SHAPE = 0.01;
const MOST_PICTURE_PX = 1280;
const originals = Object.fromEntries(REPLACED.map(name => [name, PictureInPicture[name]]));

const hasSize = video => video.videoWidth > 0 && video.videoHeight > 0;

const shapes = new WeakMap();
const pictures = new WeakMap();

// The player has the keyboard once it opens, and its keys are the browser's as it came: someone
// who chose another shortcut for picture-in-picture couldn't put the video back with it.
function useOwnShortcut(player, window) {
  const own = window.document.getElementById("key_togglePictureInPicture");
  // the browser takes this off a key once it is changed
  if (!own || own.hasAttribute("data-l10n-id")) {
    return;
  }
  const [shipped, ...others] = player.document.querySelectorAll(
    '[command="View:PictureInPicture"]'
  );
  if (!shipped) {
    return;
  }
  const key = shipped.cloneNode();
  key.removeAttribute("data-l10n-id");
  for (const name of ["key", "keycode", "modifiers"]) {
    if (own.hasAttribute(name)) {
      key.setAttribute(name, own.getAttribute(name));
    } else {
      key.removeAttribute(name);
    }
  }
  // a key counts as it was when it was put in
  const keys = shipped.parentNode;
  const fresh = keys.cloneNode();
  for (const other of others) {
    other.remove();
  }
  shipped.replaceWith(key);
  fresh.append(...keys.childNodes);
  keys.replaceWith(fresh);
}

export class MarsPictureInPictureParent extends JSWindowActorParent {}

function pictureFor(page, video) {
  if (video.playing) {
    return null;
  }
  try {
    return page.getActor("MarsPictureInPicture").sendQuery("Picture", video.videoRef);
  } catch {
    // a page Mars has no part in, such as one of the browser's own
    return null;
  }
}

// The pixels come from the page's process, so what they say about themselves is checked.
function isPicture(picture) {
  const { width, height, pixels } = picture ?? {};
  return (
    [width, height].every(side => Number.isInteger(side) && side > 0 && side <= MOST_PICTURE_PX) &&
    pixels instanceof ArrayBuffer &&
    pixels.byteLength === width * height * 4
  );
}

async function coverUntilPlaying(player, asked) {
  let isPlaying = false;
  let cover = null;
  const { setIsPlayingState } = player;
  player.setIsPlayingState = playing => {
    setIsPlayingState(playing);
    if (playing) {
      isPlaying = true;
      cover?.remove();
    }
  };
  const picture = await asked;
  if (player.closed || isPlaying || !isPicture(picture)) {
    return;
  }
  const { width, height, pixels } = picture;
  const { document } = player;
  cover = document.createElement("canvas");
  Object.assign(cover, { width, height });
  Object.assign(cover.style, {
    position: "absolute",
    inset: "0",
    width: "100%",
    height: "100%",
    objectFit: "cover",
    pointerEvents: "none",
  });
  cover
    .getContext("2d")
    .putImageData(new player.ImageData(new Uint8ClampedArray(pixels), width, height), 0, 0);
  document.getElementById("controls").before(cover);
}

function followShape(player, video) {
  const shape = video.videoWidth / video.videoHeight;
  if (Math.abs(shape / shapes.get(player) - 1) < SAME_SHAPE) {
    return;
  }
  shapes.set(player, shape);
  const { outerWidth: width, outerHeight: height } = player;
  const [pid, ...sizes] = [
    Services.appinfo.processID,
    width,
    height,
    video.videoWidth,
    video.videoHeight,
  ].map(Math.round);
  const [playerWidth, playerHeight, videoWidth, videoHeight] = sizes;
  new UnixSocket(runtimeFile("hypr", HYPRLAND, ".socket.sock")).send(
    `eval mars_picture_in_picture_shape(${pid}, { width = ${playerWidth}, height = ${playerHeight} }, ` +
      `{ width = ${videoWidth}, height = ${videoHeight} })`
  );
}

// Answered before the player opens, which has the keyboard or not from its first moment. Without
// an answer it opens all the same.
function openNextWithoutKeyboard() {
  const { promise, resolve } = Promise.withResolvers();
  if (HYPRLAND) {
    const asking = new UnixSocket(runtimeFile("hypr", HYPRLAND, ".socket.sock"), {
      closed: resolve,
    });
    asking.send("eval mars_picture_in_picture_without_keyboard()");
    setTimeout(() => asking.close(), ANSWER_MS);
  } else {
    resolve();
  }
  return promise;
}

function closePanels(document) {
  // someone is using the player with the keyboard
  if (document.getElementById("controls").hasAttribute("keying")) {
    return;
  }
  for (const [button, panel] of Object.entries(PANELS)) {
    if (!document.getElementById(panel).classList.contains("hide")) {
      document.getElementById(button).click();
    }
  }
}

let switchedOn = null;

function closePanelsWhenLeft(player) {
  const { document } = player;
  const controls = document.getElementById("controls");
  const { signal } = switchedOn;
  let left = 0;
  const waitToClose = () => {
    left = player.setTimeout(closePanels, LEFT_FOR_MS, document);
  };
  controls.addEventListener("mouseleave", waitToClose, { signal });
  controls.addEventListener("mouseenter", () => player.clearTimeout(left), { signal });
}

// Before the window shows: the rules are gone by when it does.
function titlePlayer(window) {
  window.addEventListener(
    "DOMContentLoaded",
    () => {
      const { document } = window;
      if (document.documentURI === PLAYER) {
        document.querySelector("title").removeAttribute("data-l10n-id");
        document.title = PLAYER_TITLE;
      }
    },
    { once: true }
  );
}

const replacements = {
  fitToScreen(window, video) {
    return originals.fitToScreen.call(this, window, hasSize(video) ? video : USUAL_SIZE);
  },

  // Asked for before the player opens: from then on the page shows a note in the video's place.
  handlePictureInPictureRequest(page, video) {
    pictures.set(video, pictureFor(page, video));
    return originals.handlePictureInPictureRequest.call(this, page, video);
  },

  async openPipWindow(window, video) {
    if (video.autoFocus === false) {
      await openNextWithoutKeyboard();
    }
    const player = await originals.openPipWindow.call(this, window, video);
    const { videoWidth, videoHeight } = hasSize(video) ? video : USUAL_SIZE;
    shapes.set(player, videoWidth / videoHeight);
    closePanelsWhenLeft(player);
    useOwnShortcut(player, window);
    if (pictures.get(video)) {
      coverUntilPlaying(player, pictures.get(video)).catch(console.error);
    }
    return player;
  },

  resizePictureInPictureWindow(video, actor) {
    if (!hasSize(video)) {
      return;
    }
    const player = HYPRLAND && this.getWeakPipPlayer(actor);
    if (player) {
      followShape(player, video);
    } else {
      originals.resizePictureInPictureWindow.call(this, video, actor);
    }
  },
};

export function start(undo) {
  undo(inEveryPage("PictureInPicture", "picture-in-picture", [], { allFrames: true }));
  switchedOn = new AbortController();
  undo(() => switchedOn.abort());
  Object.assign(PictureInPicture, replacements);
  undo(() => Object.assign(PictureInPicture, originals));
  Services.obs.addObserver(titlePlayer, "domwindowopened");
  undo(() => Services.obs.removeObserver(titlePlayer, "domwindowopened"));
}
