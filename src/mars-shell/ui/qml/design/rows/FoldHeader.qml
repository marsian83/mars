pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: fold

    property string text
    property string trail
    property bool open: true
    signal toggled()

    readonly property real tall: 30

    width: parent ? parent.width : implicitWidth
    implicitHeight: Tokens.headerAbove + tall
    activeFocusOnTab: true
    Accessible.role: Accessible.Button
    Accessible.name: fold.text
    Accessible.description: fold.trail
    Accessible.expandable: true
    Accessible.expanded: fold.open
    Accessible.onPressAction: fold.toggled()
    Keys.onPressed: event => {
        if (ListKeys.activates(event)) {
            event.accepted = true
            fold.toggled()
        }
    }

    Item {
        id: ground
        y: Tokens.headerAbove
        width: fold.width
        height: fold.tall
    }
    Row {
        x: Tokens.rowInset
        y: ground.y
        height: ground.height
        spacing: Tokens.controlGap
        TurnChevron {
            anchors.verticalCenter: parent.verticalCenter
            open: fold.open
            color: hover.hovered ? Theme.alpha(Theme.fg, Tokens.secondaryAlpha) : Theme.alpha(Theme.fg, Tokens.tertiaryAlpha)
            Behavior on color { ColorAnimation { duration: Tokens.stateMs } }
        }
        Txt {
            anchors.verticalCenter: parent.verticalCenter
            role: "header"
            text: fold.text
            color: hover.hovered ? Theme.fg : Theme.alpha(Theme.fg, Tokens.secondaryAlpha)
            Behavior on color { ColorAnimation { duration: Tokens.stateMs } }
        }
    }
    Txt {
        anchors.right: parent.right
        anchors.rightMargin: Tokens.rowInset
        y: ground.y
        height: ground.height
        role: "meta"
        num: true
        text: fold.trail
    }

    HoverHandler { id: hover }
    TapHandler { gesturePolicy: TapHandler.ReleaseWithinBounds; onTapped: fold.toggled() }

    FocusRing {
        visible: fold.activeFocus
        around: ground
        cornerRadius: Tokens.small
    }
}
