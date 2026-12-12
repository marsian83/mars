import QtQuick

Item {
    enum FillMode { Stretch, PreserveAspectFit, PreserveAspectCrop }

    property int fillMode: VideoOutput.PreserveAspectFit
    readonly property rect contentRect: Qt.rect(0, 0, width, height)
}
