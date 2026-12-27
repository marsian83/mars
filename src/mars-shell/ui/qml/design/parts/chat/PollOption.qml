pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: option

    property string name
    property int votes: 0
    property real share: 0
    property bool chosen: false
    property var voters: []
    property bool answerable: true
    signal clicked()
    signal votersWanted()

    readonly property bool named: voters.length > 0

    readonly property real padTop: 6
    readonly property real padSide: 8
    readonly property real padBottom: 8
    readonly property real nameGap: 10
    readonly property real barAbove: 7
    readonly property real barIndent: 28
    readonly property real barHeight: 4
    readonly property real trackAlpha: 0.14

    implicitHeight: padTop + Math.max(check.height, label.implicitHeight) + barAbove + barHeight + padBottom

    onShareChanged: bar.target = share
    Component.onCompleted: bar.jump(share)

    Spring { id: bar; essential: true; feel: Feels.glide }

    Tint {
        x: -option.padSide
        width: option.width + 2 * option.padSide
        height: option.height
        radius: Tokens.control
        level: hover.hovered && option.answerable ? Tokens.hover : 0
    }
    RoundCheck {
        id: check
        y: option.padTop + (Math.max(height, label.implicitHeight) - height) / 2
        chosen: option.chosen
    }
    Txt {
        id: label
        x: check.width + option.nameGap
        y: option.padTop
        width: tally.x - x - option.nameGap
        text: option.name
        wrapMode: Text.WrapAtWordBoundaryOrAnywhere
    }
    Row {
        id: tally
        x: option.width - width
        y: label.y + (label.height - height) / 2
        spacing: Tokens.controlGap
        FaceRow {
            visible: option.named
            anchors.verticalCenter: parent.verticalCenter
            people: option.voters
            TapHandler {
                gesturePolicy: TapHandler.ReleaseWithinBounds
                onTapped: option.votersWanted()
            }
        }
        Txt {
            anchors.verticalCenter: parent.verticalCenter
            role: "sub"
            num: true
            text: option.votes > 0 ? String(option.votes) : ""
        }
    }
    Item {
        x: option.barIndent
        y: option.padTop + Math.max(check.height, label.implicitHeight) + option.barAbove
        width: option.width - option.barIndent
        height: option.barHeight
        RoundedBox {
            anchors.fill: parent
            radius: height / 2
            color: Theme.alpha(Theme.fg, option.trackAlpha)
        }
        RoundedBox {
            visible: bar.value > 0.001
            width: Math.max(height, parent.width * Math.min(1, bar.value))
            height: parent.height
            radius: height / 2
            color: Theme.accent
        }
    }
    TipHover {
        id: hover
        enabled: option.answerable
        text: option.named ? Format.names(option.voters.map(person => person.name), option.votes) : ""
        cursorShape: Qt.PointingHandCursor
    }
    TapHandler {
        enabled: option.answerable
        gesturePolicy: TapHandler.ReleaseWithinBounds
        onTapped: option.clicked()
    }
    SecondaryTap {
        enabled: option.named
        onAsked: option.votersWanted()
    }
}
