// Zen's own short messages at the edge of its window, with the words of localization/*/mars.ftl.

const SOURCE = "mars";
const FILE = "mars.ftl";

const knowing = new WeakSet();

function learnWords(window) {
  if (knowing.has(window)) {
    return;
  }
  knowing.add(window);
  const registry = L10nRegistry.getInstance();
  if (!registry.hasSource(SOURCE)) {
    registry.registerSources([
      new L10nFileSource(SOURCE, "app", ["en-US"], "resource://mars/localization/{locale}/"),
    ]);
  }
  window.document.l10n.addResourceIds([FILE]);
}

// options are Zen's (ZenToasts.mjs): l10nArgs for the words, descriptionId for a second line,
// whose arguments are the options themselves. Nothing when the window has closed meanwhile.
export function showToast(window, id, options = {}) {
  if (!window.closed) {
    learnWords(window);
    window.gZenUIManager.showToast(id, options);
  }
}

// At once, for one that another takes the place of.
export function hideToast(window, id) {
  const toasts = window.document?.getElementById("zen-toast-container")?.children ?? [];
  [...toasts].find(toast => toast._messageId === id)?.remove();
}
