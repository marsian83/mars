import QtQuick

Item {
    objectName: "mediaCard"
    property bool following: false
    property int turnedOn: 0
    implicitWidth: 320
    implicitHeight: 180
    onFollowingChanged: turnedOn += following ? 1 : 0
}
