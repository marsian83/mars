import QtQuick

Item {
    property var wallpaper
    property var notes
    property var texture
    property var wall
    property string output
    property string secret
    property string text
    property string refused
    property string who
    property string picture
    property var others
    property color color
    property font font
    property real zoom
    property real size
    property real textSize
    property real widest
    property real depth
    property real unit
    property real dot
    property real sigma
    property real drop
    property real pad
    property real digitHeight: 1
    property real solid
    property real offset
    property real shadeShare
    property real dropShare
    property int elide
    property rect wallRect
    property bool num
    property bool morphs
    property bool checking
    property bool closed
    property bool shown
    property bool reading
    property bool matched
    property bool active
    property bool showsMusic
    property bool following
    property bool camera
    property bool microphone
    property bool microphoneMuted
    property bool screen
    signal entered(string secret)
    signal edited(string secret)
    signal picked(int uid)
    signal dismissed()
    signal typed(string text)
    signal cameraTurnedOff()
    signal microphoneMuteAsked()
    function play(): void {}
    function take(): void {}
    function takeTyped(text: string): void {}
}
