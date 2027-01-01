// Hyprland keeps a held button on the surface it was pressed on only while something has the keyboard, so on an
// empty workspace an icon dragged out of the dock would lose the pointer at the dock's edge. So where nothing has
// the keyboard, the layer a button was pressed on has the focus until that button is up.
// But when another layer closes while a surface that takes no keys is focused, Hyprland tells apps every button
// was released, so the focus is put down for that moment and taken again at the next motion.
#pragma once
#include "common.hpp"

namespace mars_float::held_layer {

    void onButton(const IPointer::SButtonEvent& e);
    void onMove();
    void onLayerClosing();
    void letGo();

}
