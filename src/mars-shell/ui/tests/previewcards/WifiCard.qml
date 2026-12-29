import QtQuick

Item {
    objectName: "wifiCard"
    property bool following: false
    property int turnedOn: 0
    implicitWidth: 300
    implicitHeight: 400
    onFollowingChanged: turnedOn += following ? 1 : 0
}
