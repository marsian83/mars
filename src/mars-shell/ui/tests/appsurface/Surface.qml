import QtQuick

AppSurface {
    implicitWidth: 200
    implicitHeight: 200
    shown: true

    Loader {
        objectName: "later"
        asynchronous: true
        active: false
        sourceComponent: Item {}
    }
}
