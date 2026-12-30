import QtQuick

QtObject {
    readonly property int cols: 2
    readonly property int kaoCols: 1
    function lineHeight(kind: string): int { return kind === "header" ? 1 : 10 }
}
