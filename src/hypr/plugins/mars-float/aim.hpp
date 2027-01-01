// An app dragged out of the dock: the outline shows where it would open, and letting go keeps that place
// until the shell asks for it. The shell only says when the icon is out of the dock; the pointer is followed here.
#pragma once
#include "common.hpp"

namespace mars_float::aim {

    void        begin();
    void        end();
    std::string taken();
    void        onMove(const Vector2D& pos);
    void        onButton(const IPointer::SButtonEvent& e);
    bool        onKey(const IKeyboard::SKeyEvent& e);

}
