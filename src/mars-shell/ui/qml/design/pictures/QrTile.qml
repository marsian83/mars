pragma ComponentBehavior: Bound
import QtQuick

RoundedBox {
    id: tile
    property var rows: []
    property int times: 1
    property bool paper: false
    property int target: 160
    property int box: 0
    property bool clickable: false
    property string over
    property string overGlyph
    readonly property int quiet: Math.max(Tokens.qrPad * times, Tokens.qrQuietModules * code.cell)
    readonly property bool covered: over !== ""
    readonly property real coveredAlpha: 0.18
    signal clicked()
    width: box > 0 ? box : code.width + 2 * quiet
    height: width
    radius: Tokens.control * times
    color: paper ? "white" : Theme.fg
    QrCode {
        id: code
        x: Math.round((tile.width - width) / 2)
        y: x
        rows: tile.rows
        times: tile.times
        target: tile.box > 0 && n > 0 ? Math.floor(tile.box / (n + 2 * Tokens.qrQuietModules)) * n : tile.target
        color: tile.paper ? "black" : Theme.bg
        opacity: tile.covered ? tile.coveredAlpha : 1
        Behavior on opacity { NumberAnimation { duration: Tokens.stateMs } }
    }
    Pending { id: making; active: tile.rows.length === 0 && !tile.covered }
    Spinner {
        anchors.centerIn: parent
        width: Tokens.display
        height: Tokens.display
        spinning: making.shown
        color: Theme.alpha(code.color, 0.55)
    }
    Column {
        anchors.centerIn: parent
        visible: tile.covered
        spacing: Tokens.subLeadGap
        Glyph {
            anchors.horizontalCenter: parent.horizontalCenter
            visible: tile.overGlyph !== ""
            text: tile.overGlyph
            font.pixelSize: Tokens.display
            color: code.color
        }
        Txt {
            anchors.horizontalCenter: parent.horizontalCenter
            role: "strong"
            color: code.color
            text: tile.over
        }
    }
    HoverHandler { enabled: tile.clickable; cursorShape: Qt.PointingHandCursor }
    TapHandler { enabled: tile.clickable; gesturePolicy: TapHandler.ReleaseWithinBounds; onTapped: tile.clicked() }
}
