pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: pane

    required property Item behind
    required property rect area
    required property real corner
    property var look: null
    property bool focused: true
    property real ground: !pane.look ? 1 : (pane.focused ? pane.look.ground : pane.look.others_ground ?? pane.look.ground) / 100

    x: Math.round(pane.behind.width * pane.area.x)
    y: Math.round(pane.behind.height * pane.area.y)
    width: Math.round(pane.behind.width * pane.area.width)
    height: Math.round(pane.behind.height * pane.area.height)

    BackdropStandIn {
        anchors.fill: parent
        behind: pane.behind
        seen: Qt.rect(pane.x, pane.y, pane.width, pane.height)
        corner: pane.corner
        look: pane.look
        ground: pane.ground
    }
    GlassFace {
        anchors.fill: parent
        radius: pane.corner
        ground: pane.ground
        rim: pane.look && pane.look.rim ? Tokens.glassRimLit : Theme.dark ? Tokens.glassRimDarkPlain : Tokens.glassRimLightPlain
        rimWidth: 1
    }
}
