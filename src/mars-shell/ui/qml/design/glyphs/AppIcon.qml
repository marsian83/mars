pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: appIcon

    property string name
    property var names: null
    property url source
    property string glyph
    property int size: Tokens.leadIcon
    readonly property real glyphShare: 0.5
    readonly property string localFile: decodeURIComponent(source.toString().replace(/^file:[/]{2}/, ""))
    readonly property var candidates: localFile !== "" ? [localFile] : names ?? [name]
    readonly property string file: IconTheme.firstFile(candidates, IconTheme.revision)
    readonly property bool own: IconTheme.own(file, IconTheme.revision)
    readonly property bool inked: own || Tokens.tintedAppIcons
    readonly property string logo: Tokens.tintedAppIcons && !own ? IconTheme.logo(candidates, file, IconTheme.revision) : ""
    readonly property string look: own ? "own" : logo !== "" ? "logo" : inked ? "tinted" : "original"
    readonly property bool missing: picture.file === "" || picture.status === Image.Error
    readonly property bool loaded: picture.status === Image.Ready

    implicitWidth: size
    implicitHeight: size

    Loader {
        anchors.fill: parent
        active: !appIcon.loaded && appIcon.visible
        sourceComponent: Item {
            AppIconPicture {
                id: tile
                anchors.fill: parent
                visible: false
                size: appIcon.size
                look: "tile"
            }
            AppIconInk {
                anchors.fill: parent
                source: tile
            }
            Glyph {
                anchors.centerIn: parent
                visible: appIcon.missing
                text: appIcon.glyph !== "" ? appIcon.glyph : Tokens.glyphApps
                font.pixelSize: Math.round(appIcon.size * appIcon.glyphShare)
                color: Theme.alpha(Tokens.appIconLightInk, Tokens.secondaryAlpha)
            }
        }
    }
    AppIconInk {
        anchors.fill: parent
        visible: appIcon.inked && appIcon.loaded
        source: picture
    }
    AppIconPicture {
        id: picture
        anchors.fill: parent
        visible: !appIcon.inked
        size: appIcon.size
        file: appIcon.logo !== "" ? appIcon.logo : appIcon.file
        look: file !== "" ? appIcon.look : ""
    }
}
