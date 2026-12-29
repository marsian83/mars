pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: section

    required property var scheme
    required property string accentRole
    required property list<string> colours
    required property var wallpaper
    required property bool recolour
    required property real strength
    required property var savedTheme
    required property var savedWallpaper
    required property var savedScheme
    readonly property bool savedKnown: savedTheme !== null && savedWallpaper !== null

    required property real previewHeight
    required property string title
    required property string glyph
    property string view: "desk"
    property string panel: "none"
    property bool comparing: false
    property bool cardsAhead: false
    readonly property Window window: Window.window as Window
    readonly property var output: window ? window.screen : null
    readonly property real sceneWidth: output ? output.width : Tokens.settingsWidth
    readonly property real sceneHeight: output ? output.height : Tokens.settingsHeight
    readonly property real aspect: sceneWidth / sceneHeight
    readonly property real sideBoxWidth: previewHeight * aspect
    readonly property bool beside: width - sideBoxWidth - Tokens.groupGap >= 2 * Tokens.choiceListMin + Tokens.groupGap
    readonly property real boxWidth: beside ? sideBoxWidth : Math.min(width, sideBoxWidth)
    readonly property real boxHeight: Math.round(boxWidth / aspect)
    readonly property real boxY: beside ? 0 : heading.height + Tokens.groupGap
    readonly property real panelMargin: Tokens.cardPad * 2
    readonly property real panelFrameWidth: desk.panelRect.width + 2 * panelMargin
    readonly property rect panelFrame: Qt.rect(Math.max(0, Math.min(desk.panelRect.x - panelMargin, sceneWidth - panelFrameWidth)), 0,
        panelFrameWidth, desk.panelRect.y + desk.panelRect.height + panelMargin)
    readonly property rect framed: view === "panel" ? panelFrame
        : view === "bar" ? Qt.rect(0, 0, sceneWidth / 2, Tokens.barHeight * Tokens.previewBarRows)
        : view === "code" ? desk.codeRect
        : view === "term" ? desk.termRect
        : view === "inbox" ? desk.inboxRect
        : Qt.rect(0, 0, sceneWidth, sceneHeight)

    readonly property var views: [{ key: "desk", name: "Desktop" }, { key: "bar", name: "Bar" }, { key: "code", name: "Editor" },
        { key: "term", name: "Terminal" }, { key: "inbox", name: "Inbox" }]
    readonly property var panels: [{ key: "none", name: "None" }, { key: "music", name: "Music" },
        { key: "notif", name: "Notifications" }, { key: "wifi", name: "Wi-Fi" }]

    function pickPanel(key: string): void {
        panel = key
        view = key === "none" ? "desk" : "panel"
    }

    implicitHeight: beside ? boxHeight : boxY + boxHeight

    Connections {
        target: section.Window.window
        enabled: !section.cardsAhead && preview.mapped
        function onFrameSwapped(): void {
            section.cardsAhead = true
        }
    }

    Column {
        id: heading
        x: section.beside ? section.boxWidth + Tokens.groupGap : 0
        width: section.width - x
        spacing: Tokens.groupGap
        PageTitle {
            x: Tokens.pad
            glyph: section.glyph
            text: section.title
        }
        Flow {
            id: pickers
            readonly property real pickerRoom: section.beside ? Math.floor((width - Tokens.groupGap) / 2) : width
            width: parent.width
            spacing: section.beside ? Tokens.groupGap : Tokens.gap
            ListOrSegmented {
                label: "View"
                choices: section.views
                chosen: section.view === "panel" ? "" : section.view
                listed: section.beside
                room: pickers.pickerRoom
                onPicked: key => section.view = key
            }
            ListOrSegmented {
                label: "Panel"
                choices: section.panels
                chosen: section.panel
                listed: section.beside
                room: pickers.pickerRoom
                onPicked: key => section.pickPanel(key)
            }
        }
    }

    ScreenPreview {
        id: preview
        y: section.boxY
        width: section.boxWidth
        height: section.boxHeight
        sceneWidth: section.sceneWidth
        sceneHeight: section.sceneHeight
        framed: section.framed
        comparing: section.comparing
        before: "Saved"
        after: "Now"
        caption: section.scheme ? section.scheme.name + (section.accentRole !== "" ? ` · ${section.accentRole.replace("_", " ")} accent` : "") : ""
        PreviewScreen {
            id: desk
            width: section.sceneWidth
            height: section.sceneHeight
            connector: section.output ? section.output.name : ""
            wallpaper: section.wallpaper
            recolour: section.recolour
            colours: section.colours
            strength: section.strength
            panel: section.panel
            scheme: section.scheme
            cardsAhead: section.cardsAhead
        }
        savedScene: SavedLook {
            width: section.sceneWidth
            height: section.sceneHeight
            active: section.comparing && section.savedKnown && preview.mapped
            scene: "PreviewScreen"
            properties: !section.savedKnown ? ({}) : {
                width: section.sceneWidth,
                height: section.sceneHeight,
                connector: desk.connector,
                wallpaper: section.savedWallpaper,
                recolour: false,
                colours: section.savedTheme.palette ?? [],
                strength: section.savedWallpaper.strength ?? Tokens.recolourStrength,
                panel: section.panel,
                scheme: section.savedScheme
            }
        }
    }
}
