import QtQuick

Window {
    property string output

    width: 320
    height: 200
    visible: SessionLock.held
}
