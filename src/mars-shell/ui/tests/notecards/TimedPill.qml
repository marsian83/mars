import QtQuick

Item {
    property Item panel
    property Item tapAwayArea
    property string name
    property string glyph
    property string text
    property bool on
    property real until
    property string onTip
    property var hourTip
    property string alwaysTip
    signal chose(int hours)
    signal turnedOff()
}
