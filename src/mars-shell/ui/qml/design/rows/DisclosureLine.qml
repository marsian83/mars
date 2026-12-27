pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: line

    property string glyph
    property string text
    property bool open: false
    signal toggled()

    implicitWidth: (line.glyph !== "" ? lead.implicitWidth + words.spacing : 0) + label.implicitWidth + words.spacing + chevron.width
    implicitHeight: words.implicitHeight
    activeFocusOnTab: true
    Accessible.role: Accessible.Button
    Accessible.name: line.text
    Accessible.expandable: true
    Accessible.expanded: line.open
    Accessible.onPressAction: line.toggled()
    Keys.onPressed: event => {
        if (ListKeys.activates(event)) {
            event.accepted = true
            line.toggled()
        }
    }

    Tint {
        id: ground
        x: -Tokens.disclosureOverhang
        width: Math.min(line.width, line.implicitWidth) + 2 * Tokens.disclosureOverhang
        height: line.height
        Concentric.minimum: Tokens.control
        radius: Concentric.largest
        level: hover.hovered ? Tokens.hoverBare : 0
    }

    Row {
        id: words
        width: line.width
        spacing: Tokens.controlGap
        Glyph {
            id: lead
            visible: line.glyph !== ""
            anchors.verticalCenter: parent.verticalCenter
            text: line.glyph
            font.pixelSize: Tokens.secondary
            color: Theme.alpha(Theme.fg, Tokens.secondaryAlpha)
        }
        Txt {
            id: label
            anchors.verticalCenter: parent.verticalCenter
            width: Math.min(implicitWidth, line.width - (lead.visible ? lead.width + words.spacing : 0) - chevron.width - words.spacing)
            role: "meta"
            num: true
            elide: Text.ElideRight
            text: line.text
        }
        TurnChevron {
            id: chevron
            anchors.verticalCenter: parent.verticalCenter
            height: label.height
            open: line.open
            opensBelow: true
        }
    }

    HoverHandler { id: hover; cursorShape: Qt.PointingHandCursor }
    TapHandler { gesturePolicy: TapHandler.ReleaseWithinBounds; onTapped: line.toggled() }

    FocusRing {
        visible: line.activeFocus
        around: ground
        cornerRadius: ground.radius
    }
}
