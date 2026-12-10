pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: tabs

    property var choices: []
    property string current
    property string namePrefix: "tab."
    signal picked(string key)

    readonly property real gapAbove: 4
    readonly property real tabHeight: Tokens.textSized(30)
    readonly property int symbolSize: Tokens.textSized(17)
    readonly property int textSize: Tokens.textSized(15)
    readonly property real restingOpacity: 0.5

    implicitHeight: 1 + gapAbove + tabHeight

    Hairline { width: tabs.width }
    Row {
        y: 1 + tabs.gapAbove
        Repeater {
            model: tabs.choices
            Item {
                id: tab
                required property var modelData
                readonly property bool active: modelData.key === tabs.current
                readonly property string face: modelData.face ?? "emoji"
                objectName: tabs.namePrefix + modelData.key
                width: tabs.width / tabs.choices.length
                height: tabs.tabHeight
                Tint {
                    anchors.fill: parent
                    Concentric.minimum: Tokens.smallCorner(height)
                    radius: Concentric.largest
                    level: hover.hovered ? Tokens.hoverBare : 0
                    firm: tab.active ? Tokens.selected : 0
                }
                Item {
                    anchors.fill: parent
                    opacity: tab.active ? 1 : tabs.restingOpacity
                    layer.enabled: !tab.active
                    PixelSnap.active: layer.enabled
                    layer.effect: ShaderEffect {
                        fragmentShader: "qrc:/shaders/grey.frag.qsb"
                    }
                    Text {
                        anchors.centerIn: parent
                        text: tab.modelData.glyph
                        color: Theme.fg
                        font.family: tab.face === "symbol" ? Tokens.fontGlyph : tab.face === "text" ? Tokens.fontText : Tokens.fontEmoji
                        font.pixelSize: tab.face === "symbol" ? tabs.symbolSize : tab.face === "text" ? tabs.textSize : Math.round(Tokens.glyph * Tokens.emojiScale)
                        font.weight: tab.face === "text" ? Font.Medium : Font.Normal
                        renderType: Text.NativeRendering
                    }
                }
                TipHover {
                    id: hover
                    text: tab.modelData.tip ?? ""
                    cursorShape: Qt.PointingHandCursor
                }
                TapHandler { gesturePolicy: TapHandler.ReleaseWithinBounds; onTapped: tabs.picked(tab.modelData.key) }
            }
        }
    }
}
