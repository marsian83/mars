// mars_hypr: every corner whose buttons are on screen, dropped once they have faded.
#pragma once

#include "corner.hpp"

#include <hyprland/src/managers/eventLoop/EventLoopManager.hpp>
#include <hyprland/src/managers/eventLoop/EventLoopTimer.hpp>

#include <algorithm>
#include <chrono>
#include <vector>

#pragma GCC visibility push(hidden)

namespace mars_hypr::window_buttons {

    class CCorners {
      public:
        explicit CCorners(SP<const SHost> host) : m_host(std::move(host)), m_shaders(makeShared<CShaders>(m_host)) {
            m_sweep = makeShared<CEventLoopTimer>(std::nullopt, [this](SP<CEventLoopTimer>, void*) { m_host->guarded("clearing the window buttons", [&] { sweep(); }); }, nullptr);
            g_pEventLoopManager->addTimer(m_sweep);
        }

        ~CCorners() {
            g_pEventLoopManager->removeTimer(m_sweep);
            m_shown.clear();
            setDrawing(false);
            dropQueuedElements({m_host->passName});
        }

        CCorners(const CCorners&)            = delete;
        CCorners& operator=(const CCorners&) = delete;

        bool ready() {
            return m_shaders->ready();
        }

        void clear() {
            m_shown.clear();
            sweepSoon();
        }

        void drop(const void* id) {
            if (std::erase_if(m_shown, [&](const auto& corner) { return corner->id() == id; }) > 0)
                sweepSoon();
        }

        void show(const SP<IHolder>& holder) {
            if (!find(holder->id())) {
                setDrawing(true);
                m_shown.push_back(makeUnique<CCorner>(m_host, m_shaders, holder, [this] { sweepSoon(); }));
            }
            find(holder->id())->show();
        }

        void hide(const void* id) {
            if (auto* corner = find(id))
                corner->hide();
        }

        void point(const void* id, std::optional<eButton> over, bool pressed) {
            if (auto* corner = find(id))
                corner->point(over, pressed);
        }

        bool queue(const void* id, Render::CRenderContext& ctx, const PHLMONITOR& mon) {
            auto* corner = drawsToScreen(ctx) ? find(id) : nullptr;
            return corner && corner->queue(ctx, mon);
        }

      private:
        CCorner* find(const void* id) const {
            const auto IT = id ? std::ranges::find_if(m_shown, [&](const auto& corner) { return corner->id() == id; }) : m_shown.end();
            return IT == m_shown.end() ? nullptr : IT->get();
        }

        void sweep() {
            std::erase_if(m_shown, [](const auto& corner) { return !corner->id() || corner->faded(); });
            if (m_shown.empty())
                setDrawing(false);
        }

        void sweepSoon() {
            m_sweep->updateTimeout(std::chrono::milliseconds(0));
        }

        void setDrawing(bool on) {
            if (std::exchange(m_drawing, on) != on)
                m_host->drawing(on);
        }

        SP<const SHost>          m_host;
        SP<CShaders>             m_shaders;
        std::vector<UP<CCorner>> m_shown;
        SP<CEventLoopTimer>      m_sweep;
        bool                     m_drawing = false;
    };

}

#pragma GCC visibility pop
