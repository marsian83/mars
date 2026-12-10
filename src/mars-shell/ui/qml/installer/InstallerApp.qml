pragma ComponentBehavior: Bound
import QtQuick

Window {
    id: app

    visible: true
    visibility: Window.FullScreen
    title: InstallerWords.windowTitle
    color: Theme.bg

    Component.onCompleted: {
        Tokens.reducedMotion = Host.reducedMotion
        Host.watch(app)
    }

    InstallerFlow {
        id: installer
        menu: popup
        toast: note
    }

    FocusScope {
        id: root
        anchors.fill: parent
        focus: true
        Keys.onPressed: event => {
            installer.copilot.keyDown(event)
            if (event.accepted)
                return
            if (event.key === Qt.Key_Escape) {
                event.accepted = true
                installer.back()
            } else if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter) {
                event.accepted = true
                card.shown?.proceed()
            }
        }
        Keys.onReleased: event => installer.copilot.keyUp(event)

        Image {
            anchors.fill: parent
            visible: source.toString() !== ""
            source: installer.theme?.wallpaper ? "file://" + installer.theme.wallpaper : ""
            sourceSize: Qt.size(app.width, app.height)
            fillMode: Image.PreserveAspectCrop
            asynchronous: true
            cache: false
            retainWhileLoading: true
        }

        InstallerCard {
            id: card
            anchors.centerIn: parent
            flow: installer
        }

        Toast {
            id: note
            anchors.horizontalCenter: parent.horizontalCenter
            anchors.bottom: parent.bottom
            anchors.bottomMargin: Tokens.welcomeInset
        }
    }

    Menu { id: popup }
}
