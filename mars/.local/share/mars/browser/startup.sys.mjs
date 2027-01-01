// Runs inside a browser of the Firefox family (Zen, Firefox, LibreWolf...) when it starts, with
// the browser's own privileges: the mars.cfg /usr/lib/mars/root/browser-hook (root/etc/mars in the repo)
// puts in its folder loads this folder as resource://mars/.
//
//  - the theme: mars-theme writes it into ~/.config/mars/theme, loaded now and again when it
//    asks after a change, so a running browser follows the scheme. browser.css is the pages
//    the browser draws itself; the window is zen.css in Zen, and in the others the System
//    Theme (firefox-theme/), a theme of theirs that is picked once per profile and can be
//    switched away from. None of them matches a web page; browser-sites.css recolours the
//    few websites switched on in Settings (theme/browser-sites in the repo) and matches
//    nothing else
//  - open tabs: the launcher lists them and switches to one
//  - settings: defaults.json (shared by every machine) and ~/.config/mars/theme/zen-prefs.json
//    (this machine's, from the Settings app) become the browser's defaults, so a choice made
//    in its own settings still wins
//  - the language: the system's (language.sys.mjs)
//  - mods and extensions, in Zen only (the browser Mars ships; another one keeps its own
//    choice): each Zen Mod listed in mods.json and each extension listed in extensions.json
//    (its id: where to download it) is installed once per profile; one removed later stays
//    removed
//  - features, in Zen only as well (features.sys.mjs): picture-in-picture fixes, sending to a
//    device, scroll to top, pull to reload, pop-ups that float and the rest in features/
//
// Asking a running browser: connect to $XDG_RUNTIME_DIR/mars-browser/<app>/<pid>.sock (app:
// its name in lowercase, "zen", "firefox"...), write one line, read one line of JSON back.
//   restyle     -> {"ok": true}, the features' switches read again too
//   tabs        -> {"tabs": [{id, title, url, space, pinned, essential, selected, last_used}]}
//                  (space and essential are Zen's; elsewhere null and false)
//                  (web pages only, never a private window's)
//   focus <id>  -> {"ok": true, "title": the window's title} once the tab is in front; raising
//                  the window is the asker's job (Wayland doesn't let an app raise itself)
//   sharing     -> {"sharing": [{site, tab, icon, camera, microphone, screen}]} now, and again on
//                  every change, until the asker closes the connection. One entry per page
//                  using a device: site is the tab's host (http and https only, the top page's
//                  even when a frame in it asked), tab its id for focus; both null in a private
//                  window. icon is the site's favicon as a data: URL from what the browser
//                  stored, null until it is read (a line follows) or when there is none.
//                  screen is any screen or window share: on Wayland every one a page makes
//                  reaches the browser as a window share.
//   screen-asked -> {"site": the site whose screen or window share was allowed in the last 5 s,
//                  or null when none or more than one was}: the share picker that follows a
//                  page's request names it
//   stop-screen <id> -> {"ok": true} once the tab's screen or window share is told to stop, the
//                  way the browser's own Stop Sharing does it; {"ok": false} for a tab that
//                  shares none
//   long-page <title> [<x,y>] -> {"page": a number for the page the window of that title (its start,
//                  as in a URL) shows at that point of it, null when all of it is on the screen, or
//                  it is no web page}
//   whole-page <number> <file URL> -> {"ok": true, "isCut": whether it is longer than a picture can
//                  be} once a picture of that page is in the file, or {"ok": false, "why": a sentence}
//   log         -> {"said": [the last errors of Mars's own code here and of picture-in-picture]}:
//                  a browser started from the desktop writes them nowhere

const { NetUtil } = ChromeUtils.importESModule("resource://gre/modules/NetUtil.sys.mjs");
const { PrivateBrowsingUtils } = ChromeUtils.importESModule(
  "resource://gre/modules/PrivateBrowsingUtils.sys.mjs"
);

const { AddonManager } = ChromeUtils.importESModule(
  "resource://gre/modules/AddonManager.sys.mjs"
);

const lazy = {};
ChromeUtils.defineESModuleGetters(lazy, {
  applyFeatureChoices: "resource://mars/features.sys.mjs",
  drawPage: "resource://mars/features/whole-page.sys.mjs",
  letPagesReadMars: "resource://mars/pages.sys.mjs",
  longPageIn: "resource://mars/features/whole-page.sys.mjs",
  PlacesUtils: "resource://gre/modules/PlacesUtils.sys.mjs",
  askForSystemLanguage: "resource://mars/language.sys.mjs",
  followSystemLanguage: "resource://mars/language.sys.mjs",
  webrtcUI: "resource:///modules/webrtcUI.sys.mjs",
});

const SEEDED_MODS = "mars.mods.seeded";
const SEEDED_EXTENSIONS = "mars.extensions.seeded";
const PICKED_THEME = "mars.theme.picked";
const THEME_ID = "system-theme@mars";
const THEME_ADDRESS = "resource://mars-theme/";
const IS_ZEN = Services.appinfo.name === "Zen";

const sheets = Cc["@mozilla.org/content/style-sheet-service;1"].getService(
  Ci.nsIStyleSheetService
);

function inFolder(folder, ...names) {
  const file = folder.clone();
  for (const name of names) {
    file.append(name);
  }
  return file;
}

const themeFolder = inFolder(
  Services.dirsvc.get("Home", Ci.nsIFile),
  ".config",
  "mars",
  "theme"
);
const themeSheets = ["browser.css", ...(IS_ZEN ? ["zen.css"] : []), "browser-sites.css"].map(
  name => inFolder(themeFolder, name)
);
const loaded = new Map();
const featureChoices = inFolder(themeFolder, "browser-features.json");
const themeAddon = inFolder(themeFolder, "firefox-theme");

Services.io
  .getProtocolHandler("resource")
  .QueryInterface(Ci.nsIResProtocolHandler)
  .setSubstitution("mars-theme", Services.io.newFileURI(themeAddon));

// A sheet goes in as its text (a data: address), not as its file: a web page's process may
// not read the home folder once it runs, so a sheet named by its path loads when the browser starts
// and then vanishes from every open page at the first reload.
function restyle() {
  for (const sheet of themeSheets) {
    const was = loaded.get(sheet.leafName);
    if (was) {
      sheets.unregisterSheet(was, sheets.USER_SHEET);
      loaded.delete(sheet.leafName);
    }
    const text = sheet.exists() ? Cu.readUTF8File(sheet) : "";
    if (text) {
      const uri = Services.io.newURI(
        `data:text/css;charset=utf-8,${encodeURIComponent(text)}`
      );
      sheets.loadAndRegisterSheet(uri, sheets.USER_SHEET);
      loaded.set(sheet.leafName, uri);
    }
  }
}

// The System Theme is installed again from its folder, so a new scheme shows at once. It is
// picked only the first time: someone who chose another theme keeps it. Installing it again
// would also pick it, so while another theme is on it is installed again only once it is
// picked again (followThemeWhenPicked). With the scheme not followed ([browser] follow_theme
// off) mars-theme leaves its manifest empty, and the theme goes, to be picked again once it is
// followed again. One install runs at a time: a restyle can be asked for twice at once.
let installingTheme = false;
let themeFollowed = Promise.resolve();

function followTheme() {
  const run = themeFollowed.then(followThemeNow);
  themeFollowed = run.catch(() => {});
  return run;
}

async function followThemeNow() {
  const manifest = inFolder(themeAddon, "manifest.json");
  const theme = await AddonManager.getAddonByID(THEME_ID);
  if (!manifest.exists() || manifest.fileSize === 0) {
    await theme?.uninstall();
    Services.prefs.clearUserPref(PICKED_THEME);
    return;
  }
  const picked = Services.prefs.getBoolPref(PICKED_THEME, false);
  if (picked && theme && !theme.isActive) {
    return;
  }
  installingTheme = true;
  try {
    // installing it again may leave it off, when the browser remembers another theme as the
    // last one picked
    const installed = await AddonManager.installBuiltinAddon(THEME_ADDRESS);
    if (!installed.isActive) {
      await installed.enable();
    }
    Services.prefs.setBoolPref(PICKED_THEME, true);
  } finally {
    installingTheme = false;
  }
}

function followThemeWhenPicked() {
  AddonManager.addAddonListener({
    onEnabled(addon) {
      if (addon.id === THEME_ID && !installingTheme) {
        followTheme().catch(console.error);
      }
    },
  });
}

function browserWindows() {
  return [...Services.wm.getEnumerator("navigator:browser")].filter(
    window => !PrivateBrowsingUtils.isWindowPrivate(window)
  );
}

const tabIds = new WeakMap();
let tabsNamed = 0;

function idOf(tab) {
  if (!tabIds.has(tab)) {
    tabsNamed += 1;
    tabIds.set(tab, String(tabsNamed));
  }
  return tabIds.get(tab);
}

function addressOf(tab, window) {
  const unloaded = window.SessionStore.getLazyTabValue(tab, "url");
  return unloaded || tab.linkedBrowser?.currentURI?.spec || "";
}

function tabsOf(window) {
  return window.gZenWorkspaces?.allStoredTabs ?? window.gBrowser.tabs;
}

function openTabs() {
  const tabs = [];
  for (const window of browserWindows()) {
    const spaces = window.gZenWorkspaces;
    for (const tab of tabsOf(window)) {
      const url = addressOf(tab, window);
      if (!/^https?:/.test(url)) {
        continue;
      }
      tabs.push({
        id: idOf(tab),
        title: tab.label,
        url,
        space: spaces?.getWorkspaceFromId(tab.getAttribute("zen-workspace-id"))?.name ?? null,
        pinned: tab.pinned,
        essential: tab.hasAttribute("zen-essential"),
        selected: tab.selected,
        last_used: tab.lastAccessed,
      });
    }
  }
  return tabs;
}

async function focusTab(id) {
  for (const window of browserWindows()) {
    const tab = [...tabsOf(window)].find(each => idOf(each) === id);
    if (!tab) {
      continue;
    }
    await window.gZenWorkspaces?.switchTabIfNeeded(tab);
    window.gBrowser.selectedTab = tab;
    return { ok: true, title: window.document.title };
  }
  return { ok: false };
}

function stopScreen(id) {
  for (const window of browserWindows()) {
    const tab = [...tabsOf(window)].find(each => idOf(each) === id);
    if (!tab) {
      continue;
    }
    const browser = tab.linkedBrowser;
    if (!browser?._sharingState?.webRTC?.screen) {
      return { ok: false };
    }
    lazy.webrtcUI.clearPermissionsAndStopSharing(["screen"], browser);
    return { ok: true };
  }
  return { ok: false };
}

const SCREEN_ASK_FRESH_MS = 5000;
const screenGrants = [];

// Allowing a page's share grants it the one-shot MediaManagerVideo permission and files the
// device under its window in webrtcUI.activePerms, as "screen" or "window" for a screen share.
function noteScreenGrant(subject, _topic, change) {
  const permission = subject?.QueryInterface(Ci.nsIPermission);
  if (!["added", "changed"].includes(change) || permission?.type !== "MediaManagerVideo") {
    return;
  }
  const { principal } = permission;
  const web = ["http", "https"].some(scheme => principal.schemeIs(scheme));
  if (principal.privateBrowsingId || !web) {
    return;
  }
  const now = Date.now();
  while (screenGrants.length && now - screenGrants[0].at > SCREEN_ASK_FRESH_MS) {
    screenGrants.shift();
  }
  screenGrants.push({ site: Services.io.newURI(principal.spec).displayHostPort, at: now });
}

function sharesScreen(site) {
  for (const window of browserWindows()) {
    for (const tab of tabsOf(window)) {
      const browser = tab.linkedBrowser;
      if (!browser || siteOf(browser) !== site) {
        continue;
      }
      const frames = browser.browsingContext?.getAllBrowsingContextsInSubtree() ?? [];
      for (const frame of frames) {
        const devices = lazy.webrtcUI.activePerms.get(frame.currentWindowGlobal?.outerWindowId);
        if ([...(devices?.values() ?? [])].some(source => ["screen", "window"].includes(source))) {
          return true;
        }
      }
    }
  }
  return false;
}

function screenAsked() {
  const now = Date.now();
  const sites = new Set(
    screenGrants.filter(grant => now - grant.at <= SCREEN_ASK_FRESH_MS).map(grant => grant.site)
  );
  const [site] = sites;
  return { site: sites.size === 1 && sharesScreen(site) ? site : null };
}

function siteOf(browser) {
  const address = browser.currentURI;
  return ["http", "https"].includes(address?.scheme) ? address.displayHostPort : null;
}

// webrtcUI forgets a closed tab's or window's streams only later, and tells no one when it
// does, so every list leaves out pages on their way out
function stillOpen(stream) {
  return (
    stream.browser?.isConnected &&
    !stream.tab?.closing &&
    !stream.browser.ownerDocument?.defaultView?.closed
  );
}

// a muted microphone or a paused camera is still listed, as disabled
function capturing(state) {
  return state === Ci.nsIMediaManagerService.STATE_CAPTURE_ENABLED;
}

const SITE_ICON_SIZE = 64;
const LONGEST_SITE_ICON = 64 * 1024;
// a site's favicon as a data: URL, null while it is looked up; only sites sharing now are kept
const siteIcons = new Map();

function iconOf(site, browser) {
  if (!site) {
    return null;
  }
  if (!siteIcons.has(site)) {
    siteIcons.set(site, null);
    lookUpIcon(site, browser.currentURI);
  }
  return siteIcons.get(site);
}

// the favicon Places already stored for the page, never fetched; a page with none yet is
// looked up again at the next change
async function lookUpIcon(site, address) {
  let icon = null;
  try {
    const favicon = await lazy.PlacesUtils.favicons.getFaviconForPage(address, SITE_ICON_SIZE);
    icon = favicon?.dataURI?.spec ?? null;
  } catch {}
  if (!siteIcons.has(site)) {
    return;
  }
  if (!icon || icon.length > LONGEST_SITE_ICON) {
    siteIcons.delete(site);
    return;
  }
  siteIcons.set(site, icon);
  tellSharing();
}

function sharingNow() {
  const streams = lazy.webrtcUI.getActiveStreams(true, true, true, false, true);
  const pages = streams.filter(stillOpen).map(stream => {
    const hidden = PrivateBrowsingUtils.isBrowserPrivate(stream.browser);
    const site = hidden ? null : siteOf(stream.browser);
    return {
      site,
      tab: hidden || !stream.tab ? null : idOf(stream.tab),
      icon: iconOf(site, stream.browser),
      camera: capturing(stream.types.camera),
      microphone: capturing(stream.types.microphone),
      screen: capturing(stream.types.screen) || capturing(stream.types.window),
    };
  });
  const sharing = new Set(pages.map(page => page.site));
  for (const site of siteIcons.keys()) {
    if (!sharing.has(site)) {
      siteIcons.delete(site);
    }
  }
  return pages;
}

const sharingWatchers = new Set();
const sharingWindows = new Map();

function tellSharing() {
  const line = `${JSON.stringify({ sharing: sharingNow() })}\n`;
  for (const watcher of sharingWatchers) {
    if (watcher.sent === line) {
      continue;
    }
    watcher.sent = line;
    let whole = false;
    try {
      whole = watcher.output.writeString(line);
      watcher.output.flush();
    } catch {}
    if (!whole) {
      stopWatchingSharing(watcher);
    }
  }
}

function followSharingIn(window) {
  if (sharingWindows.has(window) || !window.gBrowser) {
    return;
  }
  const listeners = {
    TabAttrModified: event => {
      if (event.detail.changed.includes("sharing")) {
        tellSharing();
      }
    },
    TabClose: () => tellSharing(),
    unload: () => {
      unfollowSharingIn(window);
      tellSharing();
    },
  };
  for (const [type, listener] of Object.entries(listeners)) {
    window.addEventListener(type, listener);
  }
  sharingWindows.set(window, listeners);
}

function unfollowSharingIn(window) {
  for (const [type, listener] of Object.entries(sharingWindows.get(window) ?? {})) {
    window.removeEventListener(type, listener);
  }
  sharingWindows.delete(window);
}

function windowOpened(window) {
  followSharingIn(window);
}

// A watcher's output never blocks: one that stops reading is dropped when its socket fills,
// rather than holding up the browser, and loses nothing, as each line is the whole list.
function watchSharing(transport, input) {
  const output = textOutput(transport, 0);
  const watcher = { input, output, sent: null };
  if (!sharingWatchers.size) {
    for (const window of Services.wm.getEnumerator("navigator:browser")) {
      followSharingIn(window);
    }
    Services.obs.addObserver(windowOpened, "browser-delayed-startup-finished");
  }
  sharingWatchers.add(watcher);
  tellSharing();
  input.asyncWait(
    { onInputStreamReady: () => stopWatchingSharing(watcher) },
    0,
    0,
    Services.tm.mainThread
  );
}

function stopWatchingSharing(watcher) {
  if (!sharingWatchers.delete(watcher)) {
    return;
  }
  watcher.output.close();
  watcher.input.close();
  if (!sharingWatchers.size) {
    Services.obs.removeObserver(windowOpened, "browser-delayed-startup-finished");
    for (const window of [...sharingWindows.keys()]) {
      unfollowSharingIn(window);
    }
  }
}

async function answerTo(request) {
  const [verb, argument, another] = request.trim().split(" ");
  if (verb === "restyle") {
    restyle();
    if (IS_ZEN) {
      lazy.applyFeatureChoices(featureChoices);
    } else {
      await followTheme();
    }
    return { ok: true };
  }
  if (verb === "tabs") {
    return { tabs: openTabs() };
  }
  if (verb === "focus") {
    return focusTab(argument);
  }
  if (verb === "long-page") {
    return { page: await lazy.longPageIn(decodeURIComponent(argument ?? ""), another) };
  }
  if (verb === "whole-page") {
    return lazy.drawPage(Number(argument), another);
  }
  if (verb === "log") {
    return { said: saidLately() };
  }
  if (verb === "screen-asked") {
    return screenAsked();
  }
  if (verb === "stop-screen") {
    return stopScreen(argument);
  }
  return { ok: false };
}

function saidLately() {
  const about = /resource:\/\/mars|Mars |pictureinpicture|PictureInPicture/;
  const kept = Cc["@mozilla.org/consoleAPI-storage;1"].getService(Ci.nsIConsoleAPIStorage);
  const said = kept.getEvents().map(({ timeStamp, arguments: words, filename }) => ({
    timeStamp,
    message: `${words.map(String).join(" ")} (${filename})`,
  }));
  const thrown = Services.console
    .getMessageArray()
    .map(({ timeStamp, message }) => ({ timeStamp, message }));
  return [...said, ...thrown]
    .filter(({ message }) => about.test(message))
    .sort((one, other) => one.timeStamp - other.timeStamp)
    .slice(-50)
    .map(({ timeStamp, message }) => `${new Date(timeStamp).toISOString()} ${message}`);
}

function textOutput(transport, flags) {
  const output = Cc["@mozilla.org/intl/converter-output-stream;1"].createInstance(
    Ci.nsIConverterOutputStream
  );
  output.init(transport.openOutputStream(flags, 0, 0), "UTF-8");
  return output;
}

function serve(transport) {
  const input = transport.openInputStream(0, 0, 0).QueryInterface(Ci.nsIAsyncInputStream);
  let request = "";
  const wholeLine = {
    onInputStreamReady(stream) {
      try {
        request += NetUtil.readInputStreamToString(stream, stream.available());
      } catch {
        transport.close(Cr.NS_OK);
        return;
      }
      if (!request.includes("\n")) {
        stream.asyncWait(wholeLine, 0, 0, Services.tm.mainThread);
        return;
      }
      if (request.trim() === "sharing") {
        watchSharing(transport, input);
        return;
      }
      answerTo(request)
        .catch(error => ({ ok: false, error: String(error) }))
        .then(answer => {
          const output = textOutput(transport, Ci.nsITransport.OPEN_BLOCKING);
          output.writeString(`${JSON.stringify(answer)}\n`);
          output.flush();
          output.close();
          input.close();
        });
    },
  };
  input.asyncWait(wholeLine, 0, 0, Services.tm.mainThread);
}

function answerWhenAsked() {
  const folder = Cc["@mozilla.org/file/local;1"].createInstance(Ci.nsIFile);
  folder.initWithPath(Services.env.get("XDG_RUNTIME_DIR"));
  folder.append("mars-browser");
  folder.append(Services.appinfo.name.toLowerCase());
  if (!folder.exists()) {
    folder.create(Ci.nsIFile.DIRECTORY_TYPE, 0o700);
  }
  const socket = inFolder(folder, `${Services.appinfo.processID}.sock`);
  if (socket.exists()) {
    socket.remove(false);
  }
  const server = Cc["@mozilla.org/network/server-socket;1"].createInstance(
    Ci.nsIServerSocket
  );
  server.initWithFilename(socket, 0o600, -1);
  server.asyncListen({
    onSocketAccepted(_server, transport) {
      serve(transport);
    },
    onStopListening() {},
  });
  Services.obs.addObserver(() => {
    server.close();
    if (socket.exists()) {
      socket.remove(false);
    }
  }, "quit-application");
}

function setDefaults(prefs) {
  const defaults = Services.prefs.getDefaultBranch("");
  for (const [name, value] of Object.entries(prefs)) {
    if (typeof value === "boolean") {
      defaults.setBoolPref(name, value);
    } else if (typeof value === "number") {
      defaults.setIntPref(name, value);
    } else {
      defaults.setStringPref(name, value);
    }
  }
}

async function seedMods(window) {
  const wanted = JSON.parse(
    Cu.readUTF8URI(Services.io.newURI("resource://mars/mods.json"))
  );
  const seeded = Services.prefs.getStringPref(SEEDED_MODS, "").split(" ");
  const manager = window.gZenMods;
  const mods = await manager.getMods();
  const fresh = [];
  for (const id of wanted) {
    if (seeded.includes(id) || id in mods) {
      continue;
    }
    const mod = await manager.requestMod(id);
    if (mod) {
      mods[mod.id] = { ...mod, enabled: true };
      fresh.push(id);
    }
  }
  if (fresh.length) {
    await manager.updateMods(mods);
  }
  const known = wanted.filter(id => seeded.includes(id) || id in mods);
  Services.prefs.setStringPref(SEEDED_MODS, known.join(" "));
}

// An extension that fails to download is tried again at the next start.
async function seedExtensions() {
  const wanted = JSON.parse(
    Cu.readUTF8URI(Services.io.newURI("resource://mars/extensions.json"))
  );
  const seeded = Services.prefs.getStringPref(SEEDED_EXTENSIONS, "").split(" ");
  const known = [];
  for (const [id, address] of Object.entries(wanted)) {
    if (!seeded.includes(id) && !(await AddonManager.getAddonByID(id))) {
      const install = await AddonManager.getInstallForURL(address);
      try {
        await install.install();
      } catch (error) {
        console.error(error);
        continue;
      }
    }
    known.push(id);
  }
  Services.prefs.setStringPref(SEEDED_EXTENSIONS, known.join(" "));
}

// Each part stands alone: a typo in defaults.json must not cost the browser its theme or the
// launcher its tabs.
function sharedDefaults() {
  setDefaults(JSON.parse(Cu.readUTF8URI(Services.io.newURI("resource://mars/defaults.json"))));
}

function machineDefaults() {
  const prefs = inFolder(themeFolder, "zen-prefs.json");
  if (prefs.exists()) {
    setDefaults(JSON.parse(Cu.readUTF8File(prefs)));
  }
}

const systemLanguage = () => lazy.askForSystemLanguage();

function readyForFeatures() {
  if (IS_ZEN) {
    lazy.letPagesReadMars();
  }
}

for (const part of [restyle, sharedDefaults, machineDefaults, systemLanguage, readyForFeatures]) {
  try {
    part();
  } catch (error) {
    console.error(error);
  }
}

Services.obs.addObserver(function uiStarted() {
  Services.obs.removeObserver(uiStarted, "final-ui-startup");
  answerWhenAsked();
  Services.obs.addObserver(noteScreenGrant, "perm-changed");
}, "final-ui-startup");

Services.obs.addObserver(function firstWindow(window) {
  Services.obs.removeObserver(firstWindow, "browser-delayed-startup-finished");
  if (IS_ZEN) {
    seedMods(window).catch(console.error);
    seedExtensions().catch(console.error);
    lazy.applyFeatureChoices(featureChoices);
  } else {
    followTheme().catch(console.error);
    followThemeWhenPicked();
  }
  lazy.followSystemLanguage().catch(console.error);
}, "browser-delayed-startup-finished");
