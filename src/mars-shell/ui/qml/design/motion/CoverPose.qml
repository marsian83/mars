pragma ComponentBehavior: Bound
import QtQuick

QtObject {
    required property real progress
    readonly property bool travels: !Tokens.reducedMotion
    readonly property real at: travels ? progress : 1
    readonly property real opacity: travels ? 1 : Tokens.unit(progress)
    readonly property bool fading: opacity > 0 && opacity < 1
}
