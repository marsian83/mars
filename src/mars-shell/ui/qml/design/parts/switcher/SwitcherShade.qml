import QtQuick

Rectangle {
    required property real strength
    color: Theme.alpha(Theme.bg, strength)
}
