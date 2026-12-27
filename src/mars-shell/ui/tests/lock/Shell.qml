pragma Singleton
import QtQuick

QtObject {
    readonly property var outputs: ["one"]
    readonly property var bareOutputs: []
    function iconSpan(output: string, icon: string): var { return { left: 280, width: 30 } }
    function setShown(name: string, shown: bool): void {}
}
