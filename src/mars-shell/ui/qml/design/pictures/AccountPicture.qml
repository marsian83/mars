pragma ComponentBehavior: Bound
import QtQuick

RoundImage {
    property string picture
    property int size: 28
    readonly property real cornerShare: 0.22

    implicitWidth: size
    implicitHeight: size
    radius: Math.round(size * cornerShare)
    source: Shell.fileUrl(picture)
}
