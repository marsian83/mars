pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: screen

    required property string connector
    required property var wallpaper
    required property bool recolour
    required property list<string> colours
    required property real strength
    required property string panel
    required property var scheme
    property bool windows: true
    property bool cardsAhead: false

    readonly property var note: ({ app: "WhatsApp", summary: "Mom", body: "Did you eat? Call me when you are free", ts: Clock.minute * 60000,
        actions: [["reply", "Reply"], ["read", "Mark read"]] })
    readonly property int dockReach: dockTopic.data.shown ? Tokens.dockSlab + Tokens.dockEdge : 0
    readonly property rect usable: Qt.rect(Tokens.hyprGapsOut, Tokens.barReach + Tokens.hyprGapsOut,
        width - 2 * Tokens.hyprGapsOut, height - Tokens.barReach - dockReach - 2 * Tokens.hyprGapsOut)
    readonly property real splitX: usable.x + Math.round(usable.width * Tokens.deskSplit)
    readonly property real splitY: usable.y + Math.round(usable.height / 2)
    readonly property rect codeRect: Qt.rect(usable.x, usable.y, splitX - Tokens.hyprGapsIn - usable.x, usable.height)
    readonly property rect termRect: Qt.rect(splitX + Tokens.hyprGapsIn, usable.y, usable.x + usable.width - splitX - Tokens.hyprGapsIn,
        splitY - Tokens.hyprGapsIn - usable.y)
    readonly property rect inboxRect: Qt.rect(termRect.x, splitY + Tokens.hyprGapsIn, termRect.width, usable.y + usable.height - splitY - Tokens.hyprGapsIn)
    readonly property rect panelRect: panel === "music" ? Qt.rect(music.x, music.y, musicCard.width, musicCard.height)
        : panel === "wifi" ? Qt.rect(wifi.x, wifi.y, wifiCard.width, wifiCard.height)
        : panel === "notif" ? Qt.rect(toast.x, toast.y, noteCard.width, noteCard.height)
        : Qt.rect(0, 0, 0, 0)

    function hungX(centre: real, cardWidth: real, faceWidth: real): real {
        return Math.max(Tokens.gap, Math.min(Math.round(centre - cardWidth / 2), Math.round(faceWidth - cardWidth - Tokens.gap)))
    }

    readonly property bool settled: picture.settled
    readonly property bool toastAtEnd: barTopic.data.logo === "right"

    Topic { id: barTopic; name: "bar" }
    Topic { id: dockTopic; name: Core.catalog.indexOf("dock") >= 0 ? "dock" : "" }

    component CardHolder: Loader {
        id: holder
        required property bool picked
        required property bool ahead
        property bool held: false

        function hold(): void {
            if (!picked)
                return
            asynchronous = false
            held = true
        }

        active: held || ahead
        asynchronous: true
        onPickedChanged: holder.hold()
        Component.onCompleted: holder.hold()
    }

    Item {
        id: scene
        anchors.fill: parent

        WallpaperPicture {
            id: picture
            anchors.fill: parent
            wallpaper: screen.wallpaper
            colours: screen.colours
            recolour: screen.recolour
            strength: screen.strength
        }

        DeskWindow {
            visible: screen.windows
            x: screen.codeRect.x
            y: screen.codeRect.y
            width: screen.codeRect.width
            height: screen.codeRect.height
            active: true
            DeskEditor {
                anchors.fill: parent
                syntax: screen.scheme ? (screen.scheme.syntax ?? ({})) : ({})
            }
        }
        DeskWindow {
            visible: screen.windows
            x: screen.termRect.x
            y: screen.termRect.y
            width: screen.termRect.width
            height: screen.termRect.height
            DeskTerminal {
                anchors.fill: parent
                ansi: screen.scheme ? (screen.scheme.ansi ?? []) : []
                scheme: screen.scheme ? screen.scheme.id : ""
            }
        }
        DeskWindow {
            visible: screen.windows
            x: screen.inboxRect.x
            y: screen.inboxRect.y
            width: screen.inboxRect.width
            height: screen.inboxRect.height
            DeskInbox {
                anchors.fill: parent
            }
        }
    }

    Item {
        id: dock
        visible: !!dockTopic.data.shown
        x: Math.round((screen.width - dockSlab.width) / 2)
        y: screen.height - Tokens.dockEdge - dockSlab.height
        width: dockSlab.width
        height: dockSlab.height
        enabled: false

        BackdropStandIn {
            anchors.fill: parent
            behind: scene
            seen: Qt.rect(dock.x, dock.y, dock.width, dock.height)
            corner: dockSlab.radius
            look: Tokens.panelGlass
            ground: Tokens.glassAlpha
        }
        DockSlab {
            id: dockSlab
            blurred: false
            apps: dockTopic.data.apps ?? []
            pointedApp: ""
            drag: DockDrag {}
            flashedFor: new Set()
            inView: false
        }
    }

    BarFace {
        id: face
        width: screen.width
        height: face.room
        connector: screen.connector
        backdrop: picture
        backdropArea: Qt.rect(0, 0, face.width, face.height)
    }

    Appear {
        id: music
        y: Tokens.barReach + Tokens.gap
        x: screen.hungX(face.centreOf("media"), musicCard.width, face.width)
        origin: Qt.point(0.5, 0)
        shown: screen.panel === "music"
        PanelStandIn {
            behind: scene
            seen: Qt.rect(music.x, music.y, musicCard.width, musicCard.height)
            CardHolder {
                id: musicCard
                picked: screen.panel === "music"
                ahead: screen.cardsAhead
                sourceComponent: MediaCard {
                    following: screen.panel === "music" && musicCard.status === Loader.Ready
                }
            }
        }
    }
    Appear {
        id: wifi
        y: Tokens.barReach + Tokens.gap
        x: screen.hungX(face.centreOf("wifi"), wifiCard.width, face.width)
        origin: Qt.point(0.5, 0)
        shown: screen.panel === "wifi"
        PanelStandIn {
            behind: scene
            seen: Qt.rect(wifi.x, wifi.y, wifiCard.width, wifiCard.height)
            CardHolder {
                id: wifiCard
                picked: screen.panel === "wifi"
                ahead: screen.cardsAhead
                sourceComponent: WifiCard {
                    following: screen.panel === "wifi" && wifiCard.status === Loader.Ready
                }
            }
        }
    }
    Appear {
        id: toast
        x: screen.toastAtEnd ? screen.width - Tokens.gap - noteCard.width : Tokens.gap
        y: Tokens.barReach + Tokens.gap
        origin: Qt.point(screen.toastAtEnd ? 1 : 0, 0)
        shown: screen.panel === "notif"
        PanelStandIn {
            behind: scene
            seen: Qt.rect(toast.x, toast.y, noteCard.width, noteCard.height)
            CardHolder {
                id: noteCard
                picked: screen.panel === "notif"
                ahead: screen.cardsAhead
                sourceComponent: NoteCard {
                    width: Tokens.toastWidth
                    glass: true
                    edgeWay: screen.toastAtEnd ? 1 : -1
                    lines: 3
                    note: screen.note
                }
            }
        }
    }
}
