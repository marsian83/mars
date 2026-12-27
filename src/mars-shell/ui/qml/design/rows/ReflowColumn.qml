import QtQuick

Column {
    move: Transition {
        NumberAnimation { property: "y"; duration: Tokens.reducedMotion ? 0 : Tokens.slideMs; easing.type: Easing.OutCubic }
        NumberAnimation { property: "opacity"; to: 1; duration: Tokens.slideMs; easing.type: Easing.OutCubic }
    }
    add: Transition {
        NumberAnimation { property: "opacity"; from: 0; to: 1; duration: Tokens.slideMs; easing.type: Easing.OutCubic }
    }
}
