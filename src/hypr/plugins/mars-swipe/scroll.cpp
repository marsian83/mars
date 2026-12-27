// Tells when the fingers of a two-finger scroll leave the touchpad, as marsscroll>> lines on Hyprland's event socket.
#include "scroll.hpp"
#include "common.hpp"

#include <hyprland/src/ipc/s2/S2.hpp>

namespace mars_swipe {

namespace {

    CHyprSignalListener g_scrolled;

}

void scrollStart() {
    g_scrolled = Event::bus()->m_events.input.mouse.axis.listen([](const IPointer::SAxisEvent& scroll, Event::SCallbackInfo&) {
        // libinput ends a finger scroll with a movement of nothing, and sends none while the fingers rest
        if (scroll.source != WL_POINTER_AXIS_SOURCE_FINGER || scroll.axis != WL_POINTER_AXIS_VERTICAL_SCROLL || scroll.delta != 0.0)
            return;
        if (const auto& socket = IPC::Socket2::sock())
            socket->postEvent({.event = "marsscroll", .data = "lifted"});
    });
}

void scrollStop() {
    g_scrolled.reset();
}

}
