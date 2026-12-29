pragma Singleton
import QtQuick

QtObject {
    property int dockSlab: 60
    property int dockEdge: 8
    property int hyprGapsOut: 20
    property int hyprGapsIn: 5
    property int barReach: 40
    property int barHeight: 32
    property real deskSplit: 0.5
    property int gap: 8
    property int groupGap: 16
    property int pad: 12
    property int cardPad: 12
    property int choiceListMin: 200
    property int previewBarRows: 2
    property int settingsWidth: 1000
    property int settingsHeight: 700
    property int toastWidth: 360
    property var panelGlass: null
    property real glassAlpha: 0.5
    property real recolourStrength: 0.5
}
