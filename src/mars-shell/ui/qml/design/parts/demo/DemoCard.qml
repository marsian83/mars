pragma ComponentBehavior: Bound
import QtQuick

Appear {
    id: card

    required property string kind
    property int query: 0

    readonly property real corner: 8
    readonly property real inset: 8
    readonly property real gap: 3
    readonly property real wideGap: gap + 1
    readonly property real narrowGap: gap - 1
    readonly property real keyCorner: gap - 1
    readonly property real pictureCorner: gap + 1
    readonly property real rowHeight: 14
    readonly property real mark: 8
    readonly property real avatar: 10
    readonly property var sizes: ({
        launcher: Qt.size(170, 92), notifications: Qt.size(118, 92), clipboard: Qt.size(130, 96),
        emoji: Qt.size(118, 66), power: Qt.size(150, 46), dictation: Qt.size(150, 96), lens: Qt.size(150, 64),
        activity: Qt.size(130, 96), shortcuts: Qt.size(230, 124)
    })
    readonly property list<real> launcherRows: [40, 56, 34, 48]
    readonly property var listRows: [[48, 30], [62, 24], [40, 34], [54, 20]]
    readonly property list<real> lensLines: [70, 54, 62, 38]
    readonly property list<real> sideRows: [34, 26, 40, 30, 22, 36, 28]
    readonly property int sideChosen: 4
    readonly property real sideWidth: 56
    readonly property real titleThick: 5
    readonly property real titleLength: 44
    readonly property var shortcutRows: [[46, [14, 18]], [38, [14, 8]], [52, [14, 8]], [42, [14, 12]]]
    readonly property list<string> emoji: ["😀", "😂", "😍", "👍", "🔥", "🎉", "🙏", "😭", "🤔", "😎", "❤️", "✨", "👀", "🥳", "😴", "🚀", "🍕", "🌙"]
    readonly property list<string> powerGlyphs: [Tokens.glyphLocked, Tokens.glyphSleep, Tokens.glyphRestart, Tokens.glyphPower]
    readonly property var headers: ({ notifications: Tokens.glyphBell, clipboard: Tokens.glyphClipboard, dictation: Tokens.glyphMic, activity: Tokens.glyphActivity })
    readonly property size size: sizes[lastKind] ?? Qt.size(0, 0)
    property string lastKind

    shown: kind !== ""
    onKindChanged: if (kind !== "") lastKind = kind

    SketchSurface {
        implicitWidth: card.size.width
        implicitHeight: card.size.height
        radius: card.corner

        Loader {
            anchors.fill: parent
            anchors.margins: card.inset
            sourceComponent: card.lastKind === "launcher" ? launcher : card.lastKind === "emoji" ? emojiGrid
                           : card.lastKind === "power" ? power : card.lastKind === "lens" ? lens
                           : card.lastKind === "shortcuts" ? shortcuts : rows
        }
    }

    Component {
        id: launcher
        Column {
            spacing: card.gap
            SketchSearch {
                length: parent.width
                thick: card.rowHeight
                inset: card.inset
                gap: card.gap
                mark: card.mark
                typed: card.query
            }
            Repeater {
                model: card.launcherRows
                RoundedBox {
                    id: result
                    required property real modelData
                    required property int index
                    width: parent.width
                    height: card.rowHeight
                    radius: card.gap
                    color: index === 0 && card.query > 0 ? Theme.alpha(Theme.accent, Tokens.selected) : Theme.alpha(Theme.accent, 0)
                    Behavior on color { ColorAnimation { duration: Tokens.stateMs } }
                    Row {
                        x: card.gap
                        anchors.verticalCenter: parent.verticalCenter
                        spacing: card.gap
                        SketchLine {
                            length: card.mark
                            thick: card.mark
                            radius: card.gap
                            color: Theme.alpha(Theme.accent, Tokens.secondaryAlpha)
                        }
                        SketchLine {
                            anchors.verticalCenter: parent.verticalCenter
                            length: result.modelData
                        }
                    }
                }
            }
        }
    }

    Component {
        id: rows
        Column {
            spacing: card.wideGap
            Glyph {
                text: card.headers[card.lastKind] ?? ""
                font.pixelSize: Tokens.caption
                color: Theme.accent
            }
            Repeater {
                model: card.listRows
                Row {
                    id: entry
                    required property var modelData
                    spacing: card.wideGap
                    SketchLine {
                        length: card.avatar
                        thick: card.avatar
                        radius: card.lastKind === "notifications" ? card.avatar / 2 : card.gap
                        color: Theme.alpha(Theme.accent, Tokens.tertiaryAlpha)
                    }
                    Column {
                        anchors.verticalCenter: parent.verticalCenter
                        spacing: card.narrowGap
                        SketchLine { length: entry.modelData[0] }
                        SketchLine { length: entry.modelData[1]; color: Theme.alpha(Theme.fg, Tokens.selected) }
                    }
                }
            }
        }
    }

    Component {
        id: emojiGrid
        Grid {
            columns: 6
            spacing: card.gap
            Repeater {
                model: card.emoji
                Txt {
                    required property string modelData
                    role: "emoji"
                    text: modelData
                    size: Tokens.caption
                }
            }
        }
    }

    Component {
        id: power
        Row {
            spacing: card.inset
            anchors.centerIn: parent
            Repeater {
                model: card.powerGlyphs
                SketchLine {
                    id: action
                    required property string modelData
                    required property int index
                    length: card.size.height - 2 * card.inset
                    thick: length
                    color: index === 0 ? Theme.alpha(Theme.accent, Tokens.secondaryAlpha) : Theme.alpha(Theme.fg, Tokens.fill)
                    Glyph {
                        anchors.centerIn: parent
                        text: action.modelData
                        font.pixelSize: Tokens.secondary
                        color: Theme.fg
                    }
                }
            }
        }
    }

    Component {
        id: lens
        Row {
            spacing: card.inset
            RoundedBox {
                width: parent.height
                height: parent.height
                radius: card.pictureCorner
                gradient: Gradient {
                    GradientStop { position: 0; color: Theme.alpha(Theme.accent, Tokens.secondaryAlpha) }
                    GradientStop { position: 1; color: Theme.alpha(Theme.teal, Tokens.tertiaryAlpha) }
                }
            }
            Column {
                spacing: card.wideGap
                Repeater {
                    model: card.lensLines
                    SketchLine {
                        required property real modelData
                        required property int index
                        length: modelData
                        color: index === 0 ? Theme.fg : Theme.alpha(Theme.fg, Tokens.tertiaryAlpha)
                    }
                }
            }
        }
    }

    Component {
        id: shortcuts
        Row {
            spacing: card.inset
            Column {
                width: card.sideWidth
                spacing: card.gap
                Repeater {
                    model: card.sideRows
                    RoundedBox {
                        id: side
                        required property real modelData
                        required property int index
                        width: parent.width
                        height: card.mark
                        radius: card.gap
                        color: Theme.alpha(Theme.fg, index === card.sideChosen ? Tokens.fill : 0)
                        SketchLine {
                            x: card.gap
                            anchors.verticalCenter: parent.verticalCenter
                            length: side.modelData
                            color: side.index === card.sideChosen ? Theme.fg : Theme.alpha(Theme.fg, Tokens.selected)
                        }
                    }
                }
            }
            Column {
                id: main
                width: parent.width - card.sideWidth - card.inset
                spacing: card.wideGap
                SketchLine {
                    length: card.titleLength
                    thick: card.titleThick
                    color: Theme.fg
                }
                SketchSearch {
                    length: main.width
                    thick: card.rowHeight
                    inset: card.inset
                    gap: card.gap
                    mark: card.mark
                    typed: card.query
                }
                Repeater {
                    model: card.shortcutRows.slice(0, Math.max(1, card.shortcutRows.length - card.query))
                    Item {
                        id: shortcut
                        required property var modelData
                        required property int index
                        width: main.width
                        height: card.rowHeight
                        SketchLine {
                            x: card.gap
                            anchors.verticalCenter: parent.verticalCenter
                            length: shortcut.modelData[0]
                        }
                        Row {
                            anchors.right: parent.right
                            anchors.rightMargin: card.gap
                            anchors.verticalCenter: parent.verticalCenter
                            spacing: card.narrowGap
                            Repeater {
                                model: shortcut.modelData[1]
                                SketchLine {
                                    required property real modelData
                                    length: modelData
                                    thick: card.mark
                                    radius: card.keyCorner
                                    color: Theme.alpha(Theme.fg, Tokens.fill)
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
