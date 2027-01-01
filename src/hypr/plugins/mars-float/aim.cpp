#include "aim.hpp"
#include "edge_wish.hpp"
#include "keys.hpp"
#include "listen.hpp"
#include "mars_hypr/open_place.hpp"

#include <hyprland/src/managers/input/InputManager.hpp>
#include <hyprland/src/state/MonitorState.hpp>

namespace mars_float::aim {

    namespace {

        using mars_hypr::ruleNameOf;
        using mars_hypr::SOpenPlace;

        bool        g_aiming = false;
        std::string g_taken;

        std::string placeUnderPointer() {
            if (const auto ANSWER = edge_wish::answer()) {
                const auto* PART = std::get_if<SPart>(&ANSWER->wish);
                return textOf(SOpenPlace{.kind      = PART ? nameOf(*PART) : mars_hypr::OPEN_WHOLE,
                                         .box       = edge_wish::boxOf(ANSWER->ground, ANSWER->wish, nullptr),
                                         .workspace = ruleNameOf(ANSWER->ground.workspace)});
            }
            const auto POINTER = g_pInputManager->getMouseCoordsInternal().round();
            const auto MONITOR = State::monitorState()->query().vec(POINTER).run();
            const auto WS      = MONITOR ? MONITOR->getCurrentWorkspace() : nullptr;
            if (!WS || Fullscreen::controller()->getFullscreenModes(WS).internal == Fullscreen::FSMODE_FULLSCREEN)
                return "";
            return textOf(SOpenPlace{.kind = mars_hypr::OPEN_HERE, .box = {POINTER, {1, 1}}, .workspace = ruleNameOf(WS)});
        }

        void letGo() {
            g_taken = placeUnderPointer();
            end();
        }

    }

    void begin() {
        if (!listening())
            return;
        g_aiming = true;
        g_taken.clear();
        edge_wish::begin(nullptr);
        edge_wish::follow(g_pInputManager->getMouseCoordsInternal());
    }

    void end() {
        if (std::exchange(g_aiming, false))
            edge_wish::end();
    }

    std::string taken() {
        end();
        return std::exchange(g_taken, {});
    }

    void onMove(const Vector2D& pos) {
        if (g_aiming)
            edge_wish::follow(pos);
    }

    void onButton(const IPointer::SButtonEvent& e) {
        if (g_aiming && e.button == BTN_LEFT && e.state == WL_POINTER_BUTTON_STATE_RELEASED)
            letGo();
    }

    bool onKey(const IKeyboard::SKeyEvent& e) {
        if (!g_aiming || e.state != WL_KEYBOARD_KEY_STATE_PRESSED || keys::symbolOf(e.keycode) != XKB_KEY_Escape)
            return false;
        end();
        if (const auto& socket = IPC::Socket2::sock())
            socket->postEvent({.event = "marsfloat", .data = "aim,off"});
        return true;
    }

}
