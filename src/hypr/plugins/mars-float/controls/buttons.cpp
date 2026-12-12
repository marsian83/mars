#include "buttons.hpp"
#include "../drawing.hpp"
#include "../minimize.hpp"
#include "../modes.hpp"
#include "../motion.hpp"

#include <hyprland/src/desktop/view/Popup.hpp>

namespace mars_float::controls {

    namespace {

        constexpr Vector2D SMALLEST_WINDOW = {180, 80};

        bool largeEnough(const PHLWINDOW& w) {
            const auto SIZE = goalBox(w).size();
            return SIZE.x >= SMALLEST_WINDOW.x && SIZE.y >= SMALLEST_WINDOW.y;
        }

        bool popupOverCorner(const PHLWINDOW& w) {
            if (!w->popupHead())
                return false;
            const CBox CORNER = cornerOf(drawnBox(w));
            bool       over   = false;
            w->popupHead()->breadthfirst(
                [&](const SP<Desktop::View::CPopup>& popup, void*) {
                    over = over || (popup->wlSurface() && popup->mapped() && CORNER.overlaps(CBox{popup->coordsGlobal(), popup->size()}));
                },
                nullptr);
            return over;
        }

    }

    bool takesControls(const PHLWINDOW& w) {
        return w->mapped() && !w->isHidden() && !isMinimized(w) && !inMotion(w) && !isOverrideRedirect(w) && onFloatingWorkspace(w) &&
            !isFullscreen(w, Fullscreen::FSMODE_FULLSCREEN) && (w->isFloating() || isFullscreen(w, Fullscreen::FSMODE_MAXIMIZED)) && largeEnough(w) &&
            !popupOverCorner(w);
    }

    int buttonCount(const PHLWINDOW& w) {
        return canMinimize(w) ? BUTTONS : BUTTONS - 1;
    }

    CBox cornerOf(const CBox& window, double scale) {
        return {window.x + window.w - CORNER_W * scale, window.y, CORNER_W * scale, CORNER_H * scale};
    }

    std::optional<eButton> buttonAt(const PHLWINDOW& w, const Vector2D& pos) {
        const CBox   WINDOW = drawnBox(w);
        const double LEFT   = WINDOW.x + WINDOW.w - pos.x;
        const double DOWN   = pos.y - WINDOW.y;
        if (LEFT <= 0 || DOWN < 0 || DOWN >= INSET + SLOT)
            return std::nullopt;
        const int INDEX = sc<int>(std::max(0.0, LEFT - INSET) / SLOT);
        if (INDEX >= buttonCount(w))
            return std::nullopt;
        return sc<eButton>(INDEX);
    }

    void press(const PHLWINDOW& w, eButton button) {
        switch (button) {
            case eButton::CLOSE: std::ignore = Config::Actions::closeWindow(w); break;
            case eButton::FILL:
                Desktop::focusState()->fullWindowFocus(w, Desktop::FOCUS_REASON_CLICK);
                setFilled(w, !isFullscreen(w, Fullscreen::FSMODE_MAXIMIZED));
                break;
            case eButton::MINIMIZE: minimize(w); break;
        }
    }

}
