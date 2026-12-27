pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: entry

    required property Menu owner
    required property int index
    required property bool focused
    readonly property var modelData: entry.owner.choices[index]
    readonly property bool line: modelData === null
    readonly property var name: line ? null : modelData[0]
    readonly property bool parts: typeof name === "object" && name !== null
    readonly property var styles: line ? [] : modelData.slice(2)
    readonly property bool ticks: entry.owner.choices.some(c => c !== null && c.slice(2).indexOf("current") >= 0)
    readonly property bool checkable: entry.owner._checkable(modelData)
    readonly property bool movable: styles.indexOf("movable") >= 0
    readonly property bool heading: styles.indexOf("heading") >= 0
    readonly property bool example: styles.indexOf("example") >= 0
    readonly property int place: movable ? entry.owner.choices.slice(0, index).filter(c => c !== null && c.indexOf("movable") >= 2).length : -1
    readonly property var keys: parts ? name[4] ?? [] : []
    readonly property real leadWidth: choiceLead.visible ? choiceLead.width : 0
    readonly property real detailWidth: !detail.visible ? 0 : example ? Math.min(Math.ceil(exampleText.advanceWidth) + entry.owner.detailGap, entry.owner.exampleMost)
                                                                      : detail.implicitWidth
    readonly property real naturalWidth: line ? 0 : entry.owner.rowInset + leadWidth + label.implicitWidth + detailWidth
                                                    + Tokens.controlGap + ends.implicitWidth + ends.anchors.rightMargin

    height: line ? entry.owner.lineHeight : entry.owner.rowHeight
    Accessible.role: entry.line ? Accessible.Separator : entry.heading ? Accessible.StaticText : Accessible.MenuItem
    Accessible.name: label.text
    Accessible.checkable: entry.ticks || entry.checkable
    Accessible.checked: entry.styles.indexOf("current") >= 0 || entry.styles.indexOf("checked") >= 0
    Accessible.onPressAction: entry.owner.chooseAt(entry.index)
    transform: Reordered { order: entry.owner.arrangement; index: entry.place }

    TextMetrics {
        id: exampleText
        font: detail.font
        text: entry.example ? detail.text : ""
    }

    Rectangle {
        visible: entry.line
        x: Tokens.menuPad
        y: (entry.owner.lineHeight - 1) / 2
        width: parent.width - 2 * Tokens.menuPad
        height: 1
        color: Theme.alpha(Theme.fg, Tokens.divider)
    }
    RoundedBox {
        id: hoverFill
        visible: !entry.line && !entry.heading && !entry.focused
        anchors.fill: parent
        Concentric.minimum: Tokens.small
        color: Theme.alpha(Theme.fg, hover.hovered && entry.owner.arrangement.from < 0 ? Tokens.selected : 0)
        Behavior on color { ColorAnimation { duration: Tokens.stateMs } }
    }
    RoundedBox {
        visible: !entry.line && entry.focused
        anchors.fill: parent
        Concentric.minimum: Tokens.small
        color: Theme.alpha(Theme.fg, Tokens.selected)
    }
    Item {
        visible: !entry.line
        anchors.fill: parent
        Row {
            id: named
            x: entry.owner.rowInset
            height: parent.height
            width: ends.x - x - Tokens.controlGap
            Item {
                id: choiceLead
                readonly property string picture: entry.parts ? entry.name[3] ?? "" : ""
                readonly property bool emoji: entry.styles.indexOf("emoji") >= 0
                readonly property var iconNames: entry.parts ? entry.name[5] ?? null : null
                visible: entry.parts && (entry.name[0] !== "" || picture !== "" || !!iconNames)
                height: parent.height
                width: entry.owner.glyphColumn
                Glyph {
                    visible: entry.parts && entry.name[0] !== "" && !choiceLead.emoji && pictured.status !== Image.Ready
                    height: parent.height
                    width: parent.width
                    horizontalAlignment: Text.AlignLeft
                    text: entry.parts ? entry.name[0] : ""
                    font.pixelSize: Tokens.body
                    color: Theme.alpha(Theme.fg, Tokens.secondaryAlpha)
                }
                AccountPicture {
                    id: pictured
                    anchors.verticalCenter: parent.verticalCenter
                    size: entry.owner.pictureSize
                    picture: choiceLead.emoji ? "" : choiceLead.picture
                }
                AppIcon {
                    anchors.verticalCenter: parent.verticalCenter
                    visible: !!choiceLead.iconNames
                    names: choiceLead.iconNames
                    size: entry.owner.pictureSize
                }
                StatusEmoji {
                    anchors.verticalCenter: parent.verticalCenter
                    emoji: choiceLead.emoji && entry.parts ? entry.name[0] : ""
                    picture: choiceLead.emoji ? choiceLead.picture : ""
                }
            }
            Txt {
                id: label
                width: Math.max(0, Math.min(implicitWidth, named.width - entry.leadWidth - entry.detailWidth))
                height: parent.height
                elide: Text.ElideRight
                text: entry.parts ? entry.name[1] : (entry.name ?? "")
                role: entry.heading ? "header" : ""
                color: entry.heading ? Theme.alpha(Theme.fg, Tokens.secondaryAlpha)
                     : entry.styles.indexOf("danger") >= 0 ? Theme.red
                     : entry.styles.indexOf("disabled") >= 0 ? Theme.alpha(Theme.fg, Tokens.tertiaryAlpha) : Theme.fg
            }
            Item {
                width: entry.example ? Math.max(0, named.width - entry.leadWidth - label.width - entry.detailWidth) : 0
                height: parent.height
            }
            Txt {
                id: detail
                visible: entry.parts && (entry.name[2] ?? "") !== ""
                width: entry.example ? entry.detailWidth : implicitWidth
                height: parent.height
                elide: Text.ElideRight
                leftPadding: entry.owner.detailGap
                num: true
                text: entry.parts ? (entry.name[2] ?? "") : ""
                size: Tokens.secondary
                color: Theme.alpha(Theme.fg, Tokens.tertiaryAlpha)
            }
        }
        Row {
            id: ends
            anchors.right: parent.right
            anchors.rightMargin: handle.active ? Tokens.menuPad : entry.owner.rowInset
            height: parent.height
            spacing: Tokens.controlGap
            Txt {
                visible: entry.keys.length > 0
                height: parent.height
                text: entry.keys.join("+")
                size: Tokens.secondary
                color: Theme.alpha(Theme.fg, Tokens.tertiaryAlpha)
            }
            RoundCheck {
                visible: entry.checkable
                anchors.verticalCenter: parent.verticalCenter
                chosen: entry.styles.indexOf("checked") >= 0
            }
            Glyph {
                visible: entry.ticks
                height: parent.height
                text: entry.styles.indexOf("current") >= 0 ? Tokens.glyphCheck : ""
                color: Theme.accent
                font.pixelSize: Tokens.title
            }
            Loader {
                id: handle
                active: entry.movable && entry.owner.movables > 1
                visible: active
                anchors.verticalCenter: parent.verticalCenter
                sourceComponent: ReorderHandle {
                    order: entry.owner.arrangement
                    row: entry
                    index: entry.place
                    count: entry.owner.movables
                    corner: hoverFill.Concentric.largest
                }
            }
        }
        HoverHandler { id: hover; enabled: !entry.heading; cursorShape: Qt.PointingHandCursor }
        TapHandler { gesturePolicy: TapHandler.ReleaseWithinBounds; onTapped: entry.owner.chooseAt(entry.index) }
    }
}
