#include "corners.hpp"
#include "corner.hpp"
#include "../drawing.hpp"

namespace mars_float::controls {

    namespace {

        struct SCorners {
            std::vector<UP<CCorner>> shown;
            CHyprSignalListener      stage;
            SP<CEventLoopTimer>      sweep;
            void (*onMoved)() = nullptr;
        };

        std::optional<SCorners> g_corners;

        CCorner* cornerFor(const PHLWINDOW& w) {
            if (!g_corners || !w)
                return nullptr;
            const auto IT = std::ranges::find_if(g_corners->shown, [&](const auto& corner) { return corner->window() == w; });
            return IT == g_corners->shown.end() ? nullptr : IT->get();
        }

        void sweep() {
            std::erase_if(g_corners->shown, [](const auto& corner) { return !corner->window() || corner->faded(); });
            if (g_corners->shown.empty())
                g_corners->stage.reset();
        }

        void sweepSoon() {
            g_corners->sweep->updateTimeout(std::chrono::milliseconds(0));
        }

        void onStage(const Event::SRenderStageEvent& e) {
            if (e.stage != RENDER_POST_WINDOW || !e.context || !e.monitor || !drawsToScreen(e.context->get()))
                return;
            auto* corner = cornerFor(e.context->get().m_data.currentWindow.lock());
            if (corner && corner->queue(e.context->get(), e.monitor))
                g_corners->onMoved();
        }

        void listenForFrames() {
            if (g_corners->stage)
                return;
            g_corners->stage = Event::bus()->m_events.render.stage.listen([](const Event::SRenderStageEvent& e) {
                if (!g_broken)
                    guarded("placing the window buttons", [&] { onStage(e); });
            });
        }

    }

    void startCorners(void (*onMoved)()) {
        g_corners.emplace();
        g_corners->onMoved = onMoved;
        g_corners->sweep   = makeShared<CEventLoopTimer>(std::nullopt, [](SP<CEventLoopTimer>, void*) {
            if (g_corners && !g_broken)
                guarded("clearing the window buttons", sweep);
        }, nullptr);
        g_pEventLoopManager->addTimer(g_corners->sweep);
    }

    void stopCorners() {
        if (!g_corners)
            return;
        g_pEventLoopManager->removeTimer(g_corners->sweep);
        g_corners.reset();
        dropQueuedElements({CORNER_PASS_NAME});
    }

    void clearCorners() {
        if (g_corners)
            g_corners->shown.clear();
    }

    void dropCorner(const PHLWINDOW& w) {
        if (g_corners && std::erase_if(g_corners->shown, [&](const auto& corner) { return corner->window() == w; }) > 0)
            sweepSoon();
    }

    void showCorner(const PHLWINDOW& w) {
        if (!cornerFor(w)) {
            listenForFrames();
            g_corners->shown.push_back(makeUnique<CCorner>(w, sweepSoon));
        }
        cornerFor(w)->show();
    }

    void hideCorner(const PHLWINDOW& w) {
        if (auto* corner = cornerFor(w))
            corner->hide();
    }

    void pointCorner(const PHLWINDOW& w, std::optional<eButton> over, bool pressed) {
        if (auto* corner = cornerFor(w))
            corner->point(over, pressed);
    }

}
