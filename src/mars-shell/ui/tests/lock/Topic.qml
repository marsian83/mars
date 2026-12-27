import QtQuick

QtObject {
    property string name
    property var value: null
    readonly property var data: value ?? ({})
    signal changed()
    signal event(string name, var data)
}
