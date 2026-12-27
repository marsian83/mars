pragma Singleton
import QtQuick

QtObject {
    readonly property int mostLayouts: 4
    readonly property int usualRepeatDelay: 600
    readonly property var switchKeys: [["Alt + Space", "alt_space"], ["Alt + Shift", "alt_shift"], ["Ctrl + Shift", "ctrl_shift"], ["Caps Lock", "caps"]]

    function switchName(key: string): string {
        return switchKeys.find(([_, known]) => known === key)?.[0] ?? ""
    }
}
