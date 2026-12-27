pragma ComponentBehavior: Bound
import QtQuick

Instantiator {
    id: screens

    property FlashTold told: FlashTold { following: !SessionLock.held }

    model: told.wash.showing ? Shell.outputs : []
    delegate: LayerSurface {
        id: screen

        required property string modelData

        name: "flash"
        output: modelData
        anchors: LayerSurface.AnchorTop | LayerSurface.AnchorBottom | LayerSurface.AnchorLeft | LayerSurface.AnchorRight
        inputTransparent: true
        shown: true
        onFirstFrame: screens.told.wash.begin()

        ScreenFlash {
            width: screen.width
            height: screen.height
            colour: screens.told.colour
            wash: screens.told.wash
        }
    }
}
