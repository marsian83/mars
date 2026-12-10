pragma ComponentBehavior: Bound
import QtQuick

RoundedBox {
    id: badge
    property string glyph
    property string tone: ""
    property bool small: false
    property bool large: false
    property bool clickable: false
    property string tint: ""
    property int side: small ? 18 : large ? Tokens.badgeLarge : 28
    property string label
    property string tip
    property bool busy: false
    property bool turning: false
    property bool lit: false
    readonly property bool hovered: (hover.hovered && clickable) || lit
    readonly property real tintAlpha: 0.16
    readonly property real spinnerShare: 0.45
    signal clicked()
    signal secondaryClicked()

    width: side
    height: width
    radius: Tokens.pillCorner(width)
    border.width: small ? 2 : 0
    border.color: Theme.bg
    color: tint !== "" ? Theme.alpha(Theme.role(tint), tintAlpha)
         : tone === "on" && hovered ? Theme.shade(Theme.accent, 1.08)
         : tone !== "" ? Tokens.tone(tone, "transparent")
         : Theme.alpha(Theme.fg, Tokens.badgeAlpha + (hovered ? Tokens.hover : 0))
    Behavior on color { ColorAnimation { duration: Tokens.stateMs } }

    TurningGlyph {
        id: mark
        anchors.horizontalCenter: parent.horizontalCenter
        y: Math.round((badge.height - height) / 2)
        height: lineBox.ascent + lineBox.descent
        verticalAlignment: Text.AlignTop
        visible: badge.label === "" && !badge.busy
        turning: badge.turning
        text: badge.glyph
        font.pixelSize: badge.small ? 11 : badge.large ? Tokens.display : 15
        color: badge.tint !== "" ? Theme.role(badge.tint) : badge.large ? Theme.fg : badge.tone !== "" ? Theme.bg : Theme.alpha(Theme.fg, 0.85)
        Behavior on color { ColorAnimation { duration: Tokens.stateMs } }
        FontMetrics { id: lineBox; font: mark.font }
    }
    Spinner {
        anchors.centerIn: parent
        width: Math.round(badge.side * badge.spinnerShare)
        height: width
        spinning: badge.busy
        color: badge.tone !== "" ? Theme.bg : Theme.alpha(Theme.fg, 0.85)
    }
    Txt {
        anchors.centerIn: parent
        visible: badge.label !== "" && !badge.busy
        text: badge.label
        role: "strong"
        size: Tokens.secondary
        color: badge.tone !== "" ? Theme.bg : Theme.alpha(Theme.fg, 0.85)
    }
    TipHover {
        id: hover
        enabled: badge.clickable
        text: badge.tip
        cursorShape: Qt.PointingHandCursor
    }
    TapHandler { gesturePolicy: TapHandler.ReleaseWithinBounds; enabled: badge.clickable; onTapped: badge.clicked() }
    SecondaryTap { enabled: badge.clickable; onAsked: badge.secondaryClicked() }
}
