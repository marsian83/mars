pragma Singleton
import QtQuick

QtObject {
    readonly property bool reducedMotion: Motion.reduced
    function unit(x: real): real { return Math.min(1, Math.max(0, x)) }
}
