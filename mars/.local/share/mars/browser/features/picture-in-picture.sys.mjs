// Picture-in-picture: nine faults of the browser's own player.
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
//    new window, whatever the browser asks for. It would open over a game too.
//  - One that opens by itself stays, over the page, when someone is back there before it is open.
//  - Its button that hides the player while the video plays on has the icon of unpinning and no
//    words.

import { follow, latest } from "resource://mars/mars-core.sys.mjs";
import { inEveryPage } from "resource://mars/pages.sys.mjs";
import { UnixSocket, runtimeFile } from "resource://mars/unix-socket.sys.mjs";

const { PictureInPicture } = ChromeUtils.importESModule(
  "moz-src:///toolkit/components/pictureinpicture/PictureInPicture.sys.mjs"
);

const { setTimeout } = ChromeUtils.importESModule("resource://gre/modules/Timer.sys.mjs");

const ANSWER_MS = 300;
// a player that is ready is black until the next frames of its video reach it
const FIRST_FRAMES_MS = 180;
// in hypr/picture-in-picture.lua too
const IN_FULL_SCREEN = "something is in full screen";
const HIDE_WORDS = "Hide and keep playing";
// its words end where the button does, as the close button's: they'd leave the player
const HIDE_LOOK = `data:text/css,${encodeURIComponent(`
  #minimize { background-image: url("chrome://global/skin/icons/minus.svg") !important; }
  #minimize:is(:hover, :focus-visible)::after { float: right; transform: translateX(1em); }
`)}`;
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

const opensByItself = video => video.autoFocus === false;
const hasSize = video => video.videoWidth > 0 && video.videoHeight > 0;

const openedByThemselves = new WeakSet();
const shapes = new WeakMap();
const pictures = new WeakMap();
// what the browser knows an open player by
const actors = new WeakMap();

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

const tellHyprland = words =>
  new UnixSocket(runtimeFile("hypr", HYPRLAND, ".socket.sock")).send(`eval ${words}`);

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
  tellHyprland(
    `mars_picture_in_picture_shape(${pid}, { width = ${playerWidth}, height = ${playerHeight} }, ` +
      `{ width = ${videoWidth}, height = ${videoHeight} })`
  );
}

// Hyprland says whether something is in full screen, and gets ready for a player of this video.
// Without an answer it opens all the same.
function hasRoomForPlayer(video) {
  const { promise, resolve } = Promise.withResolvers();
  if (HYPRLAND) {
    let answer = "";
    const asking = new UnixSocket(runtimeFile("hypr", HYPRLAND, ".socket.sock"), {
      heard(text) {
        answer += text;
      },
      closed: () => resolve(!answer.includes(IN_FULL_SCREEN)),
    });
    const { videoWidth, videoHeight } = hasSize(video) ? video : USUAL_SIZE;
    const size = `{ width = ${Math.round(videoWidth)}, height = ${Math.round(videoHeight)} }`;
    asking.send(`eval mars_picture_in_picture_opens_by_itself(${size})`);
    setTimeout(() => asking.close(), ANSWER_MS);
  } else {
    resolve(true);
  }
  return promise;
}

// The lock screen covers every window, so to the browser its video is out of sight.
async function mayOpenByItself(video) {
  return !latest("session")?.locked && !latest("gamemode")?.on && (await hasRoomForPlayer(video));
}

// Whether the video itself can be seen again. The browser puts one that opened by itself back when
// its page comes into view, but listens for that only once the player is open: someone who goes
// back sooner would have both.
function isInSight(page) {
  const browser = page.browsingContext?.top.embedderElement;
  const window = browser?.documentGlobal;
  return (
    window?.gBrowser?.selectedBrowser === browser &&
    window.windowState !== window.STATE_MINIMIZED &&
    !window.isFullyOccluded
  );
}

const hide = player => player.document.getElementById("minimize").click();

// One someone opened themselves stays: they may want it beside their game.
function makeWayForGame(game) {
  if (!game?.on) {
    return;
  }
  for (const player of Services.wm.getEnumerator("Toolkit:PictureInPicture")) {
    if (openedByThemselves.has(player)) {
      hide(player);
    }
  }
}

function nameHideButton({ document, windowUtils }) {
  const button = document.getElementById("minimize");
  if (button) {
    button.removeAttribute("data-l10n-id");
    button.setAttribute("tooltip", HIDE_WORDS);
    button.setAttribute("aria-label", HIDE_WORDS);
    windowUtils.loadSheetUsingURIString(HIDE_LOOK, windowUtils.AUTHOR_SHEET);
  }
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
  async handlePictureInPictureRequest(page, video) {
    if (opensByItself(video) && (!(await mayOpenByItself(video)) || isInSight(page))) {
      return null;
    }
    pictures.set(video, pictureFor(page, video));
    await originals.handlePictureInPictureRequest.call(this, page, video);
    if (!opensByItself(video)) {
      return null;
    }
    if (isInSight(page)) {
      await this.closeSinglePipWindow({ reason: "Foregrounded", actorRef: actors.get(video) });
    } else if (HYPRLAND) {
      setTimeout(tellHyprland, FIRST_FRAMES_MS, "mars_picture_in_picture_has_picture()");
    }
  },

  async openPipWindow(window, video) {
    const player = await originals.openPipWindow.call(this, window, video);
    if (opensByItself(video)) {
      openedByThemselves.add(player);
      const { setupPlayer } = player;
      player.setupPlayer = (...how) => {
        const set = setupPlayer(...how);
        actors.set(video, set.actor);
        return set;
      };
    }
    nameHideButton(player);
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
  undo(follow("session"));
  undo(follow("gamemode", makeWayForGame));
  undo(inEveryPage("PictureInPicture", "picture-in-picture", [], { allFrames: true }));
  switchedOn = new AbortController();
  undo(() => switchedOn.abort());
  Object.assign(PictureInPicture, replacements);
  undo(() => Object.assign(PictureInPicture, originals));
  Services.obs.addObserver(titlePlayer, "domwindowopened");
  undo(() => Services.obs.removeObserver(titlePlayer, "domwindowopened"));
}
