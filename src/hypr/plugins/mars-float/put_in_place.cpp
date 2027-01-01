#include "put_in_place.hpp"
#include "halves.hpp"
#include "listen.hpp"
#include "minimize.hpp"
#include "modes.hpp"
#include "windows.hpp"
#include "mars_hypr/open_place.hpp"

namespace mars_float {

    namespace {

        // Its own size and place, on the screen of the workspace it goes to.
        CBox homeOn(const PHLWINDOW& w, const PHLWORKSPACE& ws) {
            const auto FROM = w->m_workspace ? w->m_workspace->m_monitor.lock() : nullptr;
            const auto TO   = ws->m_monitor.lock();
            const CBox HOME = halves::homeOf(w).value_or(goalBox(w));
            return FROM && TO ? HOME.copy().translate(TO->m_position - FROM->m_position) : HOME;
        }

        void putUnder(const PHLWINDOW& w, const Vector2D& point, const CBox& home) {
            const auto AREA = usableArea(w);
            if (!AREA)
                return;
            halves::forget(w);
            g_layoutManager->setTargetGeom(clampInto(CBox{(point - home.size() / 2).round(), home.size()}, *AREA), w->layoutTarget());
            later(w, eLater::PLACED_BY_HAND);
        }

    }

    bool putInPlace(const PHLWINDOW& w, const std::string& text) {
        const auto PLACE = mars_hypr::openPlaceOf(text);
        const auto WS    = PLACE ? mars_hypr::workspaceNamed(PLACE->workspace) : nullptr;
        if (!WS || !WS->space() || isPinned(w) || !w->layoutTarget())
            return false;
        restoreUnfilled(w);
        if (isFullscreen(w))
            setFilled(w, false);
        const bool TILED = !w->isFloating();
        CBox       home  = homeOn(w, WS);
        if (w->m_workspace != WS)
            w->layoutTarget()->assignToSpace(WS->space());
        if (modeOf(WS) != eMode::FLOATING)
            return true;
        if (TILED) {
            settle(w, eArrival::PLACED);
            home = goalBox(w);
        }
        if (!w->isFloating())
            return true;
        if (PLACE->kind == mars_hypr::OPEN_HERE)
            putUnder(w, PLACE->box.pos(), home);
        else if (const auto PART = partNamed(PLACE->kind))
            halves::put(w, *PART, halves::splitOn(WS), home);
        else
            setFilled(w, true);
        Desktop::windowState()->raise(w);
        return true;
    }

}
