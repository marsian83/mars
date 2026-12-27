// Code that runs inside web pages, for a feature that has to see what happens there. It is a
// window actor: a part in the page's process, made when the first of its events happens, and a
// part here that it sends messages to. A page's process can be taken over by the page, so
// whatever comes from there is a hint about that page and nothing more.

const SITES = ["https://*/*", "http://*/*"];
// where a page builds a frame of its own, as text editors do
const OWN_FRAMES = ["about:blank", "about:srcdoc"];
const PASSIVE = { mozSystemGroup: true, capture: true, passive: true };

// A page's process may read programs' folders but not the home folder, where a developer's Mars
// is (MARS_PREFIX). This lets it read this folder too; it holds only what every Mars has. Read
// when a page's process starts, so it is set before the first.
export function letPagesReadMars() {
  const folder = Services.io
    .getProtocolHandler("resource")
    .QueryInterface(Ci.nsIResProtocolHandler)
    .getSubstitution("mars")
    .QueryInterface(Ci.nsIFileURL)
    .file.clone();
  folder.normalize();
  if (!folder.path.startsWith("/usr/")) {
    Services.prefs
      .getDefaultBranch("")
      .setStringPref("security.sandbox.content.read_path_whitelist", `${folder.path}/`);
  }
}

// The page's part is Mars<name>Child in features/<file>-page.sys.mjs, the part here
// Mars<name>Parent in features/<file>.sys.mjs. In the page itself, and with allFrames in the
// frames in it too. Gives back what takes it out again.
export function inEveryPage(name, file, events, { allFrames = false } = {}) {
  ChromeUtils.registerWindowActor(`Mars${name}`, {
    parent: { esModuleURI: `resource://mars/features/${file}.sys.mjs` },
    child: {
      esModuleURI: `resource://mars/features/${file}-page.sys.mjs`,
      events: Object.fromEntries(events.map(event => [event, PASSIVE])),
    },
    matches: allFrames ? [...SITES, ...OWN_FRAMES] : SITES,
    allFrames,
    messageManagerGroups: ["browsers"],
    safeForUntrustedWebProcess: true,
  });
  return () => ChromeUtils.unregisterWindowActor(`Mars${name}`);
}

// Puts element over the actor's page: in the tab's own stack, so it moves, splits and hides with
// it. False when the tab is gone.
export function putOverPage(actor, element) {
  const stack = actor.browsingContext?.top.embedderElement?.closest(".browserStack");
  stack?.append(element);
  return Boolean(stack);
}

// Takes it away once the look of [leaving] (over-page.css) has played.
export async function leavePage(element) {
  element.toggleAttribute("leaving", true);
  await Promise.allSettled(element.getAnimations().map(animation => animation.finished));
  element.remove();
}
