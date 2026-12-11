pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: mark

    property string icon
    property string glyph
    property string corner
    readonly property bool pictured: icon !== "" && !picture.missing

    width: Tokens.badgeLarge
    height: Tokens.badgeLarge

    AppIcon {
        id: picture
        anchors.fill: parent
        visible: mark.pictured
        name: mark.icon
        size: Tokens.badgeLarge
    }
    Badge {
        visible: !mark.pictured
        large: true
        glyph: mark.glyph
    }
    Badge {
        visible: mark.corner !== ""
        small: true
        x: mark.width - width + Tokens.authMarkOverhang
        y: mark.height - height + Tokens.authMarkOverhang
        glyph: mark.corner
    }
}
