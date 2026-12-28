pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: bar

    required property FileBrowser browser
    readonly property var crumbs: browser.elsewhere ? [{ name: browser.elsewhere.name, path: "", glyph: browser.elsewhere.glyph }]
                                  : browser.folder === "" ? [{ name: "Recents", path: "", glyph: "recent" }]
                                  : browser.trail.map(crumb => crumb.path === browser.home?.path ? { name: browser.home.name, path: crumb.path, glyph: "home", home: true }
                                                                          : crumb.path === browser.targetArchive?.path ? Object.assign({ glyph: "archive" }, crumb) : crumb)
    readonly property var ellipsis: { "name": "…", "path": null }
    property int foldCount: 0
    readonly property var folded: crumbs.slice(1, 1 + foldCount)
    readonly property var visibleCrumbs: foldCount > 0 ? [crumbs[0], ellipsis].concat(crumbs.slice(1 + foldCount)) : crumbs
    property real hereRoom: Tokens.pickerCrumbMost
    readonly property var views: [
        { key: "list", glyph: Tokens.glyphListView, tip: "List", keys: "Ctrl+1" },
        { key: "grid", glyph: Tokens.glyphGridView, tip: "Grid", keys: "Ctrl+2" },
        { key: "columns", glyph: Tokens.glyphColumnsView, tip: "Columns", keys: "Ctrl+3" },
    ]
    signal searched(string text)

    property bool searchOpen: false
    readonly property bool searchFocused: search.focused
    readonly property real homeRoom: (probes.itemAt(0)?.width ?? 0) + Tokens.iconSize
    readonly property real leadRoom: steps.width + upButton.width + 2 * Tokens.relatedGap
    readonly property real fullTrail: width - leadRoom - 4 * Tokens.pad - Tokens.pickerTool - buttons.width - Tokens.relatedGap - Tokens.pickerSearchWidth
    readonly property bool compact: fullTrail < homeRoom + Tokens.pickerCurrentLeast
    readonly property bool searchShown: !compact || searchOpen || search.text !== ""
    readonly property bool tight: compact && width - leadRoom - 4 * Tokens.pad - Tokens.pickerTool - tools.width < homeRoom + Tokens.pickerCurrentLeast
    property bool homeBare: false

    function showSearch(text: string): void {
        searchWait.stop()
        search.setText(text)
    }

    function clearSearch(): void {
        searchWait.stop()
        search.clear()
        searchOpen = false
    }
    function settleSearch(): void {
        searchWait.stop()
        searched(search.text.trim())
    }
    function asksPath(text: string): bool { return text.startsWith("/") || text.startsWith("~/") }
    function searchEdited(): void {
        const typed = search.text.trim()
        if (!asksPath(typed)) {
            searchWait.restart()
            return
        }
        browser.clearSearch()
        browser.jump(typed)
    }
    function focusSearch(): void {
        searchOpen = true
        Qt.callLater(() => search.focusField())
    }

    implicitHeight: Tokens.pickerTool + 2 * Tokens.pad

    function fit(): void {
        const widths = []
        for (let i = 0; i <= crumbs.length; i++) {
            const probe = probes.itemAt(i)
            if (!probe)
                return
            widths.push(probe.width + Tokens.iconSize)
        }
        const room = trail.width
        const sum = (from, to) => widths.slice(from, to).reduce((total, width) => total + width, 0)
        const last = crumbs.length - 1
        let hidden = 0
        while (hidden < last - 1 && sum(0, 1) + sum(1 + hidden, crumbs.length) + (hidden > 0 ? widths[crumbs.length] : 0) > room)
            hidden++
        foldCount = hidden
        const others = last > 0 ? sum(0, 1) + (hidden > 0 ? widths[crumbs.length] : 0) + sum(1 + hidden, last) : 0
        homeBare = last > 0 && sum(0, 1) + (hidden > 0 ? widths[crumbs.length] : 0) + Tokens.pickerCurrentLeast + 2 * Tokens.iconSize > room
        hereRoom = Math.max(Tokens.pickerCrumbMost, room - others - Tokens.iconSize)
    }
    onCrumbsChanged: fit()
    Component.onCompleted: fit()

    Repeater {
        id: probes
        model: bar.crumbs.concat([bar.ellipsis])
        onItemAdded: bar.fit()
        Button {
            required property var modelData
            visible: false
            text: modelData.name
            glyph: modelData.glyph ? Tokens.placeGlyph(modelData.glyph) : ""
            most: Tokens.pickerCrumbMost
            onWidthChanged: bar.fit()
        }
    }

    Timer {
        id: searchWait
        interval: Tokens.searchSettleMs
        onTriggered: bar.settleSearch()
    }

    Row {
        id: lead
        x: Tokens.pad
        anchors.verticalCenter: parent.verticalCenter
        spacing: Tokens.relatedGap

        Row {
            id: steps
            GlyphButton {
                glyph: Tokens.glyphBack
                tip: "Back"
                tipKeys: "Alt+←"
                enabled: bar.browser.history.canGoBack
                onClicked: bar.browser.history.goBack()
            }
            GlyphButton {
                glyph: Tokens.glyphNext
                tip: "Forward"
                tipKeys: "Alt+→"
                enabled: bar.browser.history.canGoForward
                onClicked: bar.browser.history.goForward()
            }
        }
        GlyphButton {
            id: upButton
            visible: !bar.tight
            glyph: Tokens.glyphParent
            tip: "Up"
            tipKeys: "Alt+↑"
            enabled: bar.crumbs.length > 1
            onClicked: bar.browser.goUp()
        }
        Row {
            id: trail
            width: bar.width - x - tools.width - (bar.tight ? 2 : 4) * Tokens.pad - Tokens.pickerTool
            clip: true
            anchors.verticalCenter: parent.verticalCenter
            onWidthChanged: bar.fit()
            Repeater {
                model: bar.visibleCrumbs
                Row {
                    id: crumb
                    required property var modelData
                    required property int index
                    readonly property bool here: index === bar.visibleCrumbs.length - 1
                    readonly property string folder: crumb.modelData.path ?? ""
                    readonly property var choices: bar.browser.fileMenu.crumbChoices(folder)
                    Glyph {
                        visible: crumb.index > 0
                        anchors.verticalCenter: parent.verticalCenter
                        text: Tokens.glyphNext
                        font.pixelSize: Tokens.iconSize
                        opacity: Tokens.quietAlpha
                    }
                    Button {
                        id: crumbButton
                        text: bar.homeBare && crumb.modelData.home === true ? "" : crumb.modelData.name
                        glyph: crumb.modelData.glyph ? Tokens.placeGlyph(crumb.modelData.glyph) : ""
                        checked: crumb.here
                        tip: crumbButton.text === "" ? crumb.modelData.name : ""
                        most: crumb.here ? bar.hereRoom : Tokens.pickerCrumbMost
                        onClicked: {
                            if (crumb.modelData.path === null)
                                bar.browser.menu.under(crumbButton, bar.folded.map(folder => [folder.name, () => bar.browser.goTo(folder.path)]), "")
                            else if (!crumb.here)
                                bar.browser.goTo(crumb.modelData.path)
                        }
                        FileCarry {
                            id: carry
                            anchors.fill: parent
                            browser: bar.browser
                            file: crumb.choices.length > 0 ? { path: crumb.folder, name: crumb.modelData.name, kind: "folder" } : null
                            into: crumb.choices.length === 0 ? "" : crumb.folder
                            opens: true
                        }
                        Loader {
                            z: -1
                            anchors.fill: parent
                            active: carry.lit
                            sourceComponent: DropTint { cueing: carry.cueing }
                        }
                        SecondaryTap {
                            enabled: crumb.choices.length > 0
                            onAsked: (x, y) => bar.browser.menu.popup(crumbButton, x, y, crumb.choices, "")
                        }
                    }
                }
            }
        }
    }

    Item {
        x: lead.x + trail.x + Math.min(trail.implicitWidth, trail.width)
        width: tools.x - Tokens.relatedGap - x
        height: bar.height
        TapHandler {
            exclusiveSignals: Tokens.windowsFloat ? TapHandler.SingleTap | TapHandler.DoubleTap : TapHandler.NotExclusive
            onSingleTapped: bar.browser.jumpFromHere()
        }
    }

    Row {
        id: tools
        visible: !(bar.compact && bar.searchShown)
        anchors.right: parent.right
        anchors.rightMargin: Tokens.pad
        anchors.verticalCenter: parent.verticalCenter
        spacing: Tokens.relatedGap

        Row {
            id: buttons
            spacing: Tokens.relatedGap
            Row {
                Repeater {
                    model: bar.views
                    GlyphButton {
                        required property var modelData
                        glyph: modelData.glyph
                        tip: modelData.tip
                        tipKeys: modelData.keys
                        filled: bar.browser.view === modelData.key
                        enabled: bar.browser.folder !== "" || modelData.key !== "columns"
                        onClicked: bar.browser.setView(modelData.key)
                    }
                }
            }
            GlyphButton {
                id: moreButton
                visible: bar.browser.moreChoices !== null
                glyph: Tokens.glyphMore
                tip: "More"
                onClicked: {
                    const more = bar.browser.moreChoices
                    bar.browser.menu.under(moreButton, more(), "")
                }
            }
            GlyphButton {
                glyph: Tokens.glyphNewFolder
                tip: "New folder"
                tipKeys: "Ctrl+Shift+N"
                enabled: bar.browser.targetCanChange
                onClicked: bar.browser.newFolder()
            }
        }
        Item {
            width: bar.compact ? Tokens.pickerTool : Tokens.pickerSearchWidth
            height: Tokens.pickerTool
            GlyphButton {
                visible: bar.compact
                glyph: Tokens.glyphSearch
                tip: "Search"
                tipKeys: "Ctrl+F"
                onClicked: bar.focusSearch()
            }
        }
    }

    Field {
        id: search
        visible: bar.searchShown
        anchors.right: parent.right
        anchors.rightMargin: Tokens.pad
        anchors.verticalCenter: parent.verticalCenter
        kind: "search"
        width: bar.compact ? tools.width : Tokens.pickerSearchWidth
        placeholder: `Search “${bar.browser.searchPlaceName}”`
        onEdited: bar.searchEdited()
        onAccepted: {
            if (searchWait.running)
                bar.settleSearch()
            bar.browser.openSearchHit()
        }
        onCleared: bar.searched("")
        onFocusedChanged: {
            if (!focused && text === "")
                bar.searchOpen = false
        }
        onKeyPressed: event => {
            const by = event.key === Qt.Key_Down ? 1 : event.key === Qt.Key_Up ? -1 : 0
            if (by !== 0) {
                bar.browser.step(by, Qt.NoModifier)
                event.accepted = true
            } else if (event.key === Qt.Key_Escape) {
                bar.browser.clearSearch()
                bar.browser.focusList()
                event.accepted = true
            }
        }
    }
}
