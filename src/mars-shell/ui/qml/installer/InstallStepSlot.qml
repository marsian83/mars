pragma ComponentBehavior: Bound
import QtQuick

Page {
    id: slot

    required property real pageHeight
    property Component face: null
    readonly property InstallStep item: loader.item as InstallStep

    Loader {
        id: loader
        width: slot.width
        height: slot.pageHeight
        active: slot.pages !== null && slot.visible
        focus: true
        sourceComponent: slot.face
    }
}
