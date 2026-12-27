// mars-press: clicks and touches that start a press.
#include "input.hpp"

#include "press.hpp"

namespace mars_press {

    namespace {

        PHLWINDOW windowAt(const Vector2D& pos) {
            return Desktop::viewState()->hitTest().windowAt(pos, Desktop::View::RESERVED_EXTENTS | Desktop::View::INPUT_EXTENTS | Desktop::View::ALLOW_FLOATING);
        }

    } // namespace

    PHLWINDOW windowUnderCursor(Vector2D& mouse) {
        mouse = g_pInputManager->getMouseCoordsInternal();
        return windowAt(mouse);
    }

    namespace {

        // a press at `pos` (global logical coords), from a click or a touch
        void pressAt(const Vector2D& pos) {
            const auto W = windowAt(pos);
#ifdef MARS_HL057
            if (!W || !W->mapped() || W->isHidden())
#else
            if (!W || !W->m_isMapped || W->isHidden())
#endif
                return;
            if (cfg.skipFullscreen->value() && Fullscreen::controller()->isFullscreen(W, Fullscreen::FSMODE_FULLSCREEN))
                return;

            startPress(W, pos);
        }
    } // namespace

    void onButton(const IPointer::SButtonEvent& e) {
        if (e.state != WL_POINTER_BUTTON_STATE_PRESSED || !cfg.enabled->value())
            return;
        if (e.button != BTN_LEFT && !(e.button == BTN_RIGHT && cfg.rightClick->value()))
            return;
        // SUPER+drag moves/resizes windows; don't dent those
        if (superHeld())
            return;

        pressAt(g_pInputManager->getMouseCoordsInternal());
    }

#ifdef MARS_HL057
    // A finger doesn't move the cursor, so the window under the cursor is the
    // wrong one. The event's position is 0..1 across the touchscreen's monitor:
    // the output the device is bound to, else the focused one (as Hyprland does).
    void onTouchDown(const ITouch::SDownEvent& e) {
        if (!cfg.enabled->value() || !cfg.touch->value())
            return;

        PHLMONITOR mon;
        if (e.device && !e.device->m_boundOutput.empty())
            for (auto const& m : State::monitorState()->monitors())
                if (m->m_name == e.device->m_boundOutput)
                    mon = m;
        if (!mon)
            mon = Desktop::focusState()->monitor();
        if (!mon)
            return;

        pressAt(mon->m_position + e.pos * mon->m_size);
    }
#endif

} // namespace mars_press
