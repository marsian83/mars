pragma ComponentBehavior: Bound
import QtQuick

Image {
    id: picture

    required property int size
    required property string look
    property string file
    readonly property int pixels: Math.ceil(size * Shell.devicePixelRatio(picture))

    width: size
    height: size
    source: look !== "" ? IconTheme.picture(look, file, pixels, size <= Tokens.appIconSmall, IconTheme.revision) : ""
    smooth: true
    mipmap: true
    asynchronous: false
}
