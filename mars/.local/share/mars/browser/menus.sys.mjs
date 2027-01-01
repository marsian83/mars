// The browser's menus, for features with an item in them.

// The tab whose page a right-click was on, when it was on the page itself: not on a link, a picture,
// text or a frame in it, which have items of their own.
export function pageClicked({ gContextMenu: menu, gBrowser }) {
  const isOnPageItself =
    menu?.shouldDisplay &&
    !(menu.onLink || menu.onImage || menu.onVideo || menu.onAudio || menu.onEditable) &&
    !menu.isTextSelected &&
    !menu.inFrame;
  return isOnPageItself ? gBrowser.getTabForBrowser(menu.browser) : null;
}

export const isWebPage = address => /^https?$/.test(address?.scheme ?? "");
