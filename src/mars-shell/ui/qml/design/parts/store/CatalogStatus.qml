pragma ComponentBehavior: Bound
import QtQuick

ActionLine {
    id: status

    required property Topic store
    readonly property bool unavailable: store.data.backend === "failed"
    readonly property bool cached: store.data.catalog?.ready === true
    readonly property bool offline: store.data.online === false
    readonly property bool refreshing: store.data.catalog?.refreshing === true

    visible: store.ready && (offline || unavailable || store.data.catalog?.failed === true || loading.shown)
    glyph: refreshing ? Tokens.glyphRefresh : offline ? Tokens.glyphOffline : Tokens.glyphError
    text: refreshing ? "Getting the app catalog…"
        : unavailable ? "The Store couldn't start."
        : offline ? (cached ? "Offline · showing the saved catalog" : "Connect to the internet to get the app catalog.")
        : store.data.catalog?.unreached === true ? "Couldn’t reach the Store’s server · trying again"
        : cached ? "Couldn't update the catalog. Showing the saved copy."
        : "Couldn't load the app catalog."
    action: refreshing || offline ? "" : "Try again"
    onActed: Core.call("store.catalog", {}, Core.logged("store: retry the catalog"))

    Pending { id: loading; active: status.refreshing && !status.cached }
}
