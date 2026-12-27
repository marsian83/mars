import QtQuick

QtObject {
    property string name
    readonly property bool ready: name !== ""
    readonly property var data: name === "store.job" ? Core.job : ({})
}
