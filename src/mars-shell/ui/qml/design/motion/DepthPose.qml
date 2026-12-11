pragma ComponentBehavior: Bound
import QtQuick

Item {
    required property bool hasDepthMap
    property vector2d offset: Qt.vector2d(0, 0)
    property real back: 0
    readonly property real stepBackGrowth: 0.06
    readonly property bool moves: !Tokens.reducedMotion && hasDepthMap
    readonly property real push: Math.max(-1, Math.min(1, back)) * stepBackGrowth
    readonly property bool plain: push === 0 && offset.x === 0 && offset.y === 0
}
