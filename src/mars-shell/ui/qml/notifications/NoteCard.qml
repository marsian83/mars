pragma ComponentBehavior: Bound
import QtQuick

Swipe {
    id: card

    required property var note
    property ReplyDrafts drafts: ReplyDrafts {}
    property bool glass: false
    property int edgeWay: -1
    property int lines: 4
    property int gap: 0
    signal activate()
    signal action(string key)
    signal copyCode()
    signal replied(string text)
    signal dismiss()
    signal choicesAsked(Item button)

    readonly property bool critical: !!note && !!note.critical
    readonly property bool hovered: hover.hovered
    property bool choosing: false
    readonly property bool handled: hovered || choosing || more.activeFocus
    readonly property bool hasChoices: !!note && !!note.key

    ways: glass ? [edgeWay] : [-1, 1]
    collapse: !glass
    width: parent ? parent.width : 360
    onAway: card.dismiss()
    subject: note ? JSON.stringify([note.summary, note.body]).replace(/\d+/g, "0") : ""

    readonly property int padTop: glass ? 14 : 12
    readonly property int padRight: glass ? 16 : 14
    readonly property int padBottom: glass ? 14 : 12
    readonly property int padLeft: glass ? 14 : 12

    Item {
        width: card.width
        height: card.gap + box.height
        Item {
            id: box
            readonly property real corner: Tokens.heldCorner(Tokens.card, Tokens.defaultCard, Math.min(width, height))
            y: card.gap
            width: card.width
            height: Math.max(lead.height, texts.implicitHeight) + card.padTop + card.padBottom
            Concentric.radius: corner
            Concentric.defaultRadius: Tokens.defaultCard

            Glass {
                visible: card.glass
                anchors.fill: parent
                packed: true
            }
            Tint {
                visible: !card.glass
                anchors.fill: parent
                radius: box.corner
                level: Tokens.fill + (hover.hovered ? Tokens.hover : 0)
            }

            Item {
                id: lead
                x: card.padLeft
                y: card.padTop
                width: 40
                height: picture.visible ? 40 : appIcon.visible || themeIcon.visible ? lead.iconSize : bell.implicitHeight
                readonly property string iconName: card.note && card.note.icons ? IconTheme.first(card.note.icons, IconTheme.revision) : ""
                readonly property bool iconIsApp: !!card.note && !!card.note.icon_is_app
                readonly property int iconSize: 32
                RoundImage {
                    id: picture
                    visible: !!card.note && !!card.note.picture && status !== Image.Error
                    width: 40
                    height: 40
                    source: card.note && card.note.picture ? "file://" + card.note.picture : ""
                }
                AppIcon {
                    id: appIcon
                    visible: !picture.visible && lead.iconIsApp && lead.iconName !== ""
                    anchors.horizontalCenter: parent.horizontalCenter
                    name: lead.iconName
                    size: lead.iconSize
                }
                ThemeIcon {
                    id: themeIcon
                    visible: !picture.visible && !lead.iconIsApp && lead.iconName !== ""
                    anchors.horizontalCenter: parent.horizontalCenter
                    name: lead.iconIsApp ? "" : lead.iconName
                    size: lead.iconSize
                }
                Glyph {
                    id: bell
                    visible: !picture.visible && !appIcon.visible && !themeIcon.visible
                    width: 40
                    text: Tokens.glyphBell
                    font.pixelSize: Tokens.bellGlyph
                    color: Theme.alpha(Theme.fg, 0.5)
                }
            }

            Column {
                id: texts
                x: lead.x + lead.width + 12
                y: card.padTop
                width: box.width - x - card.padRight

                Item {
                    width: parent.width
                    height: appName.implicitHeight
                    Txt {
                        id: appName
                        width: parent.width - when.implicitWidth - 6
                        role: "caption"
                        elide: Text.ElideRight
                        text: card.note ? card.note.app : ""
                    }
                    Txt {
                        id: when
                        anchors.right: parent.right
                        role: "caption"
                        num: true
                        text: card.note ? Format.since(card.note.ts) : ""
                        opacity: card.handled ? 0 : 1
                        Behavior on opacity { NumberAnimation { duration: Tokens.stateMs } }
                    }
                    Button {
                        id: more
                        objectName: "note.more"
                        kind: "icon"
                        glyph: Tokens.glyphMore
                        tip: card.note ? `More for ${card.note.app}` : ""
                        anchors.right: close.left
                        anchors.verticalCenter: parent.verticalCenter
                        visible: card.hasChoices
                        opacity: card.handled ? 1 : 0
                        enabled: !card.going
                        Behavior on opacity { NumberAnimation { duration: Tokens.stateMs } }
                        onClicked: card.choicesAsked(more)
                    }
                    Button {
                        id: close
                        objectName: "note.close"
                        kind: "icon"
                        glyph: Tokens.glyphClose
                        anchors.right: parent.right
                        anchors.rightMargin: -6
                        anchors.verticalCenter: parent.verticalCenter
                        opacity: card.handled ? 1 : 0
                        enabled: card.handled
                        Behavior on opacity { NumberAnimation { duration: Tokens.stateMs } }
                        onClicked: card.dismiss()
                    }
                }
                Txt {
                    visible: text !== ""
                    width: parent.width
                    topPadding: 1
                    role: "strong"
                    color: card.critical ? Theme.red : Theme.fg
                    wrapMode: Text.WrapAtWordBoundaryOrAnywhere
                    maximumLineCount: 2
                    elide: Text.ElideRight
                    text: card.note ? card.note.summary : ""
                }
                Txt {
                    visible: text !== ""
                    width: parent.width
                    topPadding: 1
                    role: "body"
                    linkColor: Theme.accent
                    textFormat: Text.StyledText
                    wrapMode: Text.WrapAtWordBoundaryOrAnywhere
                    maximumLineCount: card.lines
                    elide: Text.ElideRight
                    text: card.note ? card.note.body.replace(/\n/g, "<br>") : ""
                    onLinkActivated: link => Launch.call("spawn.open", { uri: link })
                }
                NoteActions {
                    width: parent.width
                    note: card.note
                    drafts: card.drafts
                    cardName: card.objectName
                    onAction: key => card.action(key)
                    onCopyCode: card.copyCode()
                    onReplied: text => card.replied(text)
                }
            }

            HoverHandler { id: hover }
            TapHandler {
                acceptedButtons: Qt.LeftButton | Qt.RightButton
                gesturePolicy: TapHandler.ReleaseWithinBounds
                onTapped: (point, button) => {
                    if (card.dragged || card.going)
                        return
                    if (button === Qt.RightButton)
                        card.dismiss()
                    else
                        card.activate()
                }
            }
        }
    }
}
