pragma ComponentBehavior: Bound
import QtQuick

Toast {
    id: toast

    property string actionText: "Undo"
    signal undone()

    Button {
        text: toast.actionText
        onClicked: {
            toast.dismiss()
            toast.undone()
        }
    }
}
