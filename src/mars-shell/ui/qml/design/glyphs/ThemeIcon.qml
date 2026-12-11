pragma ComponentBehavior: Bound
import QtQuick

Image {
    id: themeIcon

    required property string name
    required property int size
    readonly property int pixels: Math.ceil(size * Shell.devicePixelRatio(themeIcon))

    width: size
    height: size
    source: name !== "" ? "image://icon/" + encodeURIComponent(name) : ""
    sourceSize: Qt.size(pixels, pixels)
    fillMode: Image.PreserveAspectFit
    smooth: true
    mipmap: true
    asynchronous: false
}
