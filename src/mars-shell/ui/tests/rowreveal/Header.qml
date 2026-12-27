import QtQuick

Item {
    id: header
    property string text
    readonly property Item flashArea: header
    width: 400
    implicitHeight: 20
}
