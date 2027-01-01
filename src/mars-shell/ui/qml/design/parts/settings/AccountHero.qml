pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: hero

    property string name
    property string about
    property string picture
    property int pictureRound: 0
    property bool choosing: false
    property bool renaming: false
    property real editInset: 0
    readonly property alias nameSlot: slot
    signal pictureAsked()
    signal renameAsked()

    readonly property int pictureSize: 84
    readonly property int pad: 16
    readonly property int wordsGap: 18
    readonly property int nameLine: 30
    readonly property int nameFieldMost: 320
    readonly property real coverAlpha: 0.62
    readonly property bool covered: choosing || pictureHover.hovered || face.activeFocus

    width: parent ? parent.width : implicitWidth
    implicitHeight: pictureSize + 2 * pad

    Item {
        id: face
        objectName: "users.picture"
        x: hero.pad
        y: hero.pad
        width: hero.pictureSize
        height: hero.pictureSize
        activeFocusOnTab: true
        Accessible.role: Accessible.Button
        Accessible.name: "Change picture"
        Accessible.onPressAction: hero.pictureAsked()
        Keys.onPressed: event => {
            if (ListKeys.activates(event)) {
                event.accepted = true
                hero.pictureAsked()
            }
        }

        Avatar {
            id: shown
            size: hero.pictureSize
            name: hero.name
            picture: hero.picture
            pictureRound: hero.pictureRound
        }
        RoundedBox {
            anchors.fill: parent
            radius: width / 2
            color: Qt.rgba(0, 0, 0, hero.coverAlpha)
            opacity: hero.covered ? 1 : 0
            Behavior on opacity { NumberAnimation { duration: Tokens.stateMs } }
            Txt {
                anchors.centerIn: parent
                visible: !hero.choosing
                role: "sub"
                color: "white"
                text: "Change"
            }
            Spinner {
                anchors.centerIn: parent
                visible: hero.choosing
                spinning: hero.choosing
            }
        }
        FocusRing {
            visible: face.activeFocus
            around: shown
            cornerRadius: shown.width / 2
        }
        HoverHandler { id: pictureHover; cursorShape: Qt.PointingHandCursor }
        TapHandler {
            enabled: !hero.choosing
            gesturePolicy: TapHandler.ReleaseWithinBounds
            onTapped: hero.pictureAsked()
        }
    }
    Column {
        id: words
        x: face.x + face.width + hero.wordsGap
        anchors.verticalCenter: face.verticalCenter
        width: hero.width - x - hero.pad

        Item {
            width: parent.width
            height: hero.nameLine
            Txt {
                id: title
                objectName: "users.name"
                visible: !hero.renaming
                anchors.verticalCenter: parent.verticalCenter
                width: Math.min(implicitWidth, parent.width - pencil.width - Tokens.controlGap)
                elide: Text.ElideRight
                role: "headline"
                text: hero.name
                TipHover { text: title.truncated ? hero.name : ""; cursorShape: Qt.PointingHandCursor }
                TapHandler {
                    gesturePolicy: TapHandler.ReleaseWithinBounds
                    onTapped: hero.renameAsked()
                }
            }
            GlyphButton {
                id: pencil
                objectName: "users.rename"
                visible: !hero.renaming
                x: title.width + Tokens.controlGap
                anchors.verticalCenter: parent.verticalCenter
                bare: true
                glyph: Tokens.glyphPencil
                glyphSize: Tokens.body
                tip: "Change your name"
                onClicked: hero.renameAsked()
            }
            Item {
                id: slot
                x: -hero.editInset
                width: Math.min(hero.nameFieldMost, parent.width - x)
                height: parent.height
            }
        }
        Txt {
            width: parent.width
            role: "sub"
            elide: Text.ElideRight
            text: hero.about
        }
    }
}
