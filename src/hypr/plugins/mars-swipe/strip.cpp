// Scrolls a scrolling-layout workspace's strip of columns under the fingers and lands it on a column when they lift.
#include "strip.hpp"
#include "drive.hpp"
#include "landing.hpp"
#include "spring.hpp"
#include "pad.hpp"
#include "mars_hypr/motion.hpp"
#include "mars_hypr/reach.hpp"

#include <hyprland/src/desktop/view/window/Window.hpp>
#include <hyprland/src/layout/algorithm/Algorithm.hpp>
#include <hyprland/src/layout/algorithm/tiled/scrolling/ScrollingAlgorithm.hpp>
#include <hyprland/src/layout/space/Space.hpp>
#include <hyprland/src/layout/target/Target.hpp>
#include <hyprland/src/managers/SessionLockManager.hpp>
#include <hyprland/src/managers/fullscreen/FullscreenController.hpp>

#include <optional>

namespace mars_swipe {
    using SScrollingDataOf = mars_hypr::SPrivate<struct ScrollingData, SP<Layout::Tiled::SScrollingData> Layout::Tiled::CScrollingAlgorithm::*>;
}

template struct mars_hypr::SReach<mars_swipe::SScrollingDataOf, &Layout::Tiled::CScrollingAlgorithm::m_scrollingData>;

namespace mars_swipe {

namespace {

    using Desktop::View::IGeometric;
    using Layout::Tiled::CScrollingAlgorithm;
    using Layout::Tiled::SColumnData;
    using Layout::Tiled::SScrollingData;

    constexpr double END_SLACK_PX         = 1.0;
    constexpr double MAX_PROJECTION_VIEWS = 2.0;
    constexpr size_t MIN_COLUMNS          = 2;
    constexpr double LANDED_PX            = 0.5;

    // While it lives, the tape goes only where it is shown. Hyprland scrolls to the focused column on any refresh, and
    // moving off a maximized column or onto it makes one.
    class CTapeHold {
      public:
        explicit CTapeHold(const SP<SScrollingData>& data) : m_data(data) {
            data->controller->getScrollInhibitor() = {.isInhibited = true, .offsetWhenInhibited = data->controller->getOffset()};
        }

        ~CTapeHold() {
            if (const auto DATA = m_data.lock())
                DATA->controller->getScrollInhibitor().isInhibited = false;
        }

        CTapeHold(const CTapeHold&)            = delete;
        CTapeHold& operator=(const CTapeHold&) = delete;

        void show(double offset) {
            const auto DATA = m_data.lock();
            if (!DATA)
                return;
            DATA->controller->getScrollInhibitor().offsetWhenInhibited = offset;
            DATA->controller->setOffset(offset);
            DATA->recalculate(true);
        }

      private:
        WP<SScrollingData> m_data;
    };

    struct SStrip {
        PHLWORKSPACEREF              workspace;
        PHLMONITORREF                monitor;
        WP<Layout::ITiledAlgorithm>  algorithm;
        WP<SColumnData>              startColumn;
        WP<SColumnData>              shownColumn;
        WP<SColumnData>              focused;
        double                       startOffset = 0;
        double                       drawnOffset = 0;
        double                       overscroll  = 0;
        int                          tape        = 1;
        bool                         horizontal  = true;
        bool                         stretches   = true;
        UP<CTapeHold>                hold;
        CHyprSignalListener          focus;
    };

    // The strip on its way to where it was let go for, while Reduce motion is on: the tape itself moves, as it does
    // under the fingers, because the windows' own animations are off then.
    struct SLanding {
        PHLMONITORREF               monitor;
        PHLWORKSPACEREF             workspace;
        WP<Layout::ITiledAlgorithm> algorithm;
        WP<SColumnData>             focused;
        WP<SColumnData>             inView;
        double                      goal = 0;
        CLanding                    landing;
        UP<CTapeHold>               hold;
        CHyprSignalListener         drawn;
        CHyprSignalListener         focus;
    };

    SStrip                  g_strip;
    std::optional<SLanding> g_landing;

    CScrollingAlgorithm* scrollingOf(const PHLWORKSPACE& ws) {
        const auto SPACE     = ws ? ws->space() : nullptr;
        const auto ALGORITHM = SPACE ? SPACE->algorithm() : nullptr;
        if (!ALGORITHM || !ALGORITHM->tiledAlgo())
            return nullptr;
        auto* scrolling = dynamic_cast<CScrollingAlgorithm*>(ALGORITHM->tiledAlgo().get());
        if (!scrolling)
            return nullptr;
        const auto& DATA = scrolling->*reach(SScrollingDataOf{});
        return DATA && DATA->controller ? scrolling : nullptr;
    }

    SScrollingData& dataOf(CScrollingAlgorithm& algo) {
        return *(algo.*reach(SScrollingDataOf{}));
    }

    UP<CTapeHold> holdTape(CScrollingAlgorithm& algo) {
        return makeUnique<CTapeHold>(algo.*reach(SScrollingDataOf{}));
    }

    // A maximized column is one of the strip's own: the swipe goes on from it to the columns beside it.
    bool covered(const PHLWORKSPACE& ws) {
        const auto& CONTROLLER = Fullscreen::controller();
        const auto  OVER       = CONTROLLER->getFullscreenWindow(ws);
        return OVER && !(CONTROLLER->layoutManagedFS(OVER) && CONTROLLER->isFullscreen(OVER, Fullscreen::FSMODE_MAXIMIZED));
    }

    bool fullscreenOnOne() {
        static auto PFSONONE = CConfigValue<Config::INTEGER>("scrolling:fullscreen_on_one_column");
        return *PFSONONE;
    }

    bool fitsFocused() {
        static auto PFITMETHOD = CConfigValue<Config::INTEGER>("scrolling:focus_fit_method");
        return *PFITMETHOD != 0;
    }

    bool sameAlgorithm(const CScrollingAlgorithm* algo) {
        return algo && !g_strip.algorithm.expired() && g_strip.algorithm.get() == algo;
    }

    void showOverscroll(const PHLWORKSPACE& ws, double over) {
        if (!ws || !ws->m_renderOffset || over == g_strip.overscroll)
            return;
        g_strip.overscroll = over;
        ws->m_renderOffset->setValueAndWarp(onAxis(-g_strip.tape * over, !g_strip.horizontal));
        ws->updateWindowDecos();
    }

    void settleOverscroll(const PHLWORKSPACE& ws, double over, bool horizontal, int tapeSign) {
        if (!ws || !ws->m_renderOffset || over == 0.0)
            return;
        auto&          var    = ws->m_renderOffset;
        const Vector2D SHOWN  = onAxis(-tapeSign * over, !horizontal);
        if (var->goal() != SHOWN)
            return;
        var->setValueAndWarp(Vector2D{});
        applySpring(ws, SHOWN, 0.0, !horizontal, true);
        g_pHyprRenderer->damageMonitor(ws->m_monitor.lock());
    }

    double stripLength(CScrollingAlgorithm& algo) {
        return dataOf(algo).controller->calculateMaxExtent(algo.usableArea(), fullscreenOnOne());
    }

    double drawnBehind(CScrollingAlgorithm& algo, bool horizontal) {
        const auto COLUMN = algo.getColumnAtViewportCenter();
        if (!COLUMN)
            return 0.0;
        for (const auto& data : COLUMN->targetDatas) {
            const auto TARGET = data ? data->target.lock() : nullptr;
            const auto WINDOW = TARGET ? TARGET->window() : nullptr;
            if (WINDOW && WINDOW->size(IGeometric::GEOMETRIC_CURRENT) == WINDOW->size(IGeometric::GEOMETRIC_GOAL))
                return axis(WINDOW->position(IGeometric::GEOMETRIC_CURRENT) - WINDOW->position(IGeometric::GEOMETRIC_GOAL), !horizontal);
        }
        return 0.0;
    }

    CScrollingAlgorithm* liveStrip() {
        const auto WS  = g_strip.workspace.lock();
        const auto MON = g_strip.monitor.lock();
        if (!WS || !MON || !MON->m_enabled || WS->m_monitor.lock() != MON || MON->m_activeWorkspace != WS)
            return nullptr;
        auto* algo = scrollingOf(WS);
        return sameAlgorithm(algo) ? algo : nullptr;
    }

    double limited(double wanted, double low, double high, double view) {
        if (wanted < low)
            return low + rubber(wanted - low, view);
        if (wanted > high)
            return high + rubber(wanted - high, view);
        return wanted;
    }

    void place(CScrollingAlgorithm& algo) {
        const auto MON  = g_strip.monitor.lock();
        auto&      tape = *dataOf(algo).controller;
        const auto VIEW = algo.primaryViewportSize();
        if (!MON || VIEW <= 0.0)
            return;

        const double PAGE   = pageSize(MON, !tape.isPrimaryHorizontal());
        const double LENGTH = stripLength(algo);
        const double WANTED = g_strip.drawnOffset + g_strip.tape * g_swipe.raw / swipeDistance() * PAGE;
        const double LOW    = std::min({0.0, g_strip.startOffset, g_strip.drawnOffset});
        const double HIGH   = std::max({LENGTH - VIEW, g_strip.startOffset, g_strip.drawnOffset});
        const double DRAWN  = g_strip.stretches ? limited(WANTED, LOW, HIGH, VIEW) : std::clamp(WANTED, LOW, HIGH);
        const double KEPT   = std::max(DRAWN, 0.0);
        showOverscroll(g_strip.workspace.lock(), DRAWN - KEPT);
        g_strip.hold->show(KEPT);
        g_pHyprRenderer->damageMonitor(MON);
    }

    CScrollingAlgorithm* landingStrip() {
        const auto WS   = g_landing ? g_landing->workspace.lock() : nullptr;
        auto*      algo = scrollingOf(WS);
        if (!algo || g_landing->algorithm.expired() || g_landing->algorithm.get() != algo)
            return nullptr;
        return algo;
    }

    void showLanding(double offset) {
        g_landing->hold->show(offset);
        g_pHyprRenderer->damageMonitor(g_landing->monitor.lock());
    }

    void leaveStrip() {
        settleOverscroll(g_strip.workspace.lock(), g_strip.overscroll, g_strip.horizontal, g_strip.tape);
        g_strip        = {};
        g_swipe.active = false;
    }

    // The reasons Hyprland's scrolling layout scrolls for. The rest focus what is under the pointer, or fall back to it.
    bool picksColumn(Desktop::eFocusReason reason) {
        return Desktop::isHardInputFocusReason(reason) || reason == Desktop::FOCUS_REASON_DISPATCH_FOCUSWINDOW ||
            reason == Desktop::FOCUS_REASON_DISPATCH_MOVEWINDOWINTOGROUP || reason == Desktop::FOCUS_REASON_GROUP_CURRENT_WINDOW_CHANGE ||
            reason == Desktop::FOCUS_REASON_SWITCH_TO_WINDOW_SOFT;
    }

    void scrollTo(CScrollingAlgorithm& algo, const SP<SColumnData>& column) {
        auto& data = dataOf(algo);
        data.centerOrFitCol(column);
        data.recalculate();
    }

    // Someone who picks a column while the fingers rest, or during the landing, gets that one.
    void onFocus(PHLWINDOW, Desktop::eFocusReason reason) {
        auto*      algo    = g_landing ? landingStrip() : liveStrip();
        auto&      focused = g_landing ? g_landing->focused : g_strip.focused;
        const auto NOW     = algo ? algo->currentColumn() : nullptr;
        if (!NOW || NOW == focused.lock())
            return;
        focused = NOW;
        if (!picksColumn(reason))
            return;
        if (g_landing)
            g_landing.reset();
        else
            leaveStrip();
        scrollTo(*algo, NOW);
    }

    // The next step needs a frame of its own, and one asked for before this frame is drawn is this frame.
    void onLandingDrawn(const Event::SRenderStageEvent& e) {
        if (e.stage == RENDER_POST && g_landing && g_landing->monitor == e.monitor)
            g_pHyprRenderer->damageMonitor(e.monitor);
    }

    SP<SColumnData> columnInView(CScrollingAlgorithm& algo) {
        const auto COLUMN = algo.currentColumn();
        return COLUMN && dataOf(algo).visible(COLUMN, true) ? COLUMN : nullptr;
    }

    void startLanding(const PHLWORKSPACE& ws, const PHLMONITOR& mon, CScrollingAlgorithm& algo, double from, double speed) {
        const double GOAL = dataOf(algo).controller->getOffset();
        if (!ws || !mon || std::abs(GOAL - from) < LANDED_PX)
            return;
        g_landing = SLanding{
            .monitor   = mon,
            .workspace = ws,
            .algorithm = ws->space()->algorithm()->tiledAlgo(),
            .focused   = algo.currentColumn(),
            .inView    = columnInView(algo),
            .goal      = GOAL,
            .landing   = CLanding{GOAL - from, speed * sign(GOAL - from), LANDED_PX},
            .hold      = holdTape(algo),
            .drawn     = Event::bus()->m_events.render.stage.listen(onLandingDrawn),
            .focus     = Event::bus()->m_events.window.active.listen(onFocus),
        };
        showLanding(from);
    }

    void finishLanding() {
        auto*      algo   = landingStrip();
        const auto INVIEW = algo ? g_landing->inView.lock() : nullptr;
        if (algo)
            showLanding(g_landing->goal);
        g_landing.reset();
        // A column made wider on the way no longer fits where the landing was going.
        if (INVIEW && !dataOf(*algo).visible(INVIEW, true))
            scrollTo(*algo, INVIEW);
    }

    bool landingShown() {
        const auto MON = g_landing->monitor.lock();
        const auto WS  = g_landing->workspace.lock();
        return MON && MON->m_enabled && WS && WS->m_monitor.lock() == MON && MON->m_activeWorkspace == WS;
    }

    SP<SColumnData> flickedPast(CScrollingAlgorithm& algo, const SP<SColumnData>& from, int direction) {
        auto&   data = dataOf(algo);
        int64_t next = data.idx(from);
        if (direction == 0 || next < 0)
            return nullptr;
        do {
            next += direction;
            if (next < 0 || sc<size_t>(next) >= data.columns.size())
                return nullptr;
        } while (data.visible(data.columns.at(sc<size_t>(next)), true));
        return data.columns.at(sc<size_t>(next));
    }

}

bool stripBegin(CWorkspaceSwipeGesture* self, const ITrackpadGesture::STrackpadGestureBegin& e) {
    leaveStrip();
    const bool BACKWARD   = e.direction == TRACKPAD_GESTURE_DIR_LEFT || e.direction == TRACKPAD_GESTURE_DIR_UP;
    const bool HORIZONTAL = e.direction == TRACKPAD_GESTURE_DIR_LEFT || e.direction == TRACKPAD_GESTURE_DIR_RIGHT;
    const bool VERTICAL   = e.direction == TRACKPAD_GESTURE_DIR_UP || e.direction == TRACKPAD_GESTURE_DIR_DOWN;
    if ((!HORIZONTAL && !VERTICAL) || !g_pSessionLockManager || g_pSessionLockManager->isSessionLocked() || !g_pUnifiedWorkspaceSwipe ||
        g_pUnifiedWorkspaceSwipe->isGestureInProgress())
        return false;

    const auto MON = Desktop::focusState()->monitor();
    const auto WS  = MON ? MON->m_activeWorkspace : nullptr;
    if (!WS || MON->m_activeSpecialWorkspace || covered(WS))
        return false;

    auto* algo = scrollingOf(WS);
    if (!algo)
        return false;
    auto&        data = dataOf(*algo);
    auto&        tape = *data.controller;
    const double VIEW = algo->primaryViewportSize();
    const bool   LANDING = landingStrip() == algo;
    if (data.columns.size() < MIN_COLUMNS || tape.isPrimaryHorizontal() != HORIZONTAL || VIEW <= 0.0 || (tape.getScrollInhibitor().isInhibited && !LANDING))
        return false;
    if (!WS->m_renderOffset || WS->m_renderOffset->isBeingAnimated() || WS->m_renderOffset->value() != Vector2D{})
        return false;

    const int    TAPE   = tape.isReversed() ? -1 : 1;
    const int    SIDE   = (BACKWARD ? -1 : 1) * (e.scale < 0 ? -1 : 1) * (inverted() ? -1 : 1);
    const double OFFSET = LANDING ? g_landing->goal : tape.getOffset();
    const double DRAWN  = LANDING ? tape.getOffset() : OFFSET - TAPE * drawnBehind(*algo, HORIZONTAL);
    const bool   ONWARD = SIDE * TAPE > 0;
    const bool   HIDDEN = ONWARD ? DRAWN + VIEW < stripLength(*algo) - END_SLACK_PX : DRAWN > END_SLACK_PX;
    if (!HIDDEN)
        return false;

    if (LANDING)
        g_landing.reset();
    else
        finishLanding();
    self->cancel();
    self->ITrackpadGesture::begin(e);

    g_swipe         = {};
    g_swipe.active  = true;
    g_swipe.onStrip = true;
    g_strip         = {
        .workspace   = WS,
        .monitor     = MON,
        .algorithm   = WS->space()->algorithm()->tiledAlgo(),
        .startColumn = algo->currentColumn(),
        .shownColumn = algo->getColumnAtViewportCenter(),
        .focused     = algo->currentColumn(),
        .startOffset = OFFSET,
        .drawnOffset = DRAWN,
        .tape        = TAPE,
        .horizontal  = HORIZONTAL,
        .stretches   = !mars_hypr::reducedMotion(),
        .hold        = holdTape(*algo),
        .focus       = Event::bus()->m_events.window.active.listen(onFocus),
    };
    g_swipe.evdev = padBegin();
    return true;
}

void stripFollow(double step) {
    auto* algo = liveStrip();
    if (!algo) {
        stripStop();
        return;
    }
    if (step != 0.0)
        place(*algo);
}

void stripEnd(const ITrackpadGesture::STrackpadGestureEnd& e) {
    g_strip.hold.reset();
    auto* algo = g_swipe.active ? liveStrip() : nullptr;
    if (!algo) {
        stripStop();
        return;
    }

    auto&        data      = dataOf(*algo);
    auto&        tape      = *data.controller;
    const auto   MON       = g_strip.monitor.lock();
    const double VIEW      = algo->primaryViewportSize();
    const bool   CANCELLED = e.swipe && e.swipe->cancelled;
    if (!MON || VIEW <= 0.0) {
        stripStop();
        return;
    }

    const double PAGES_V = CANCELLED ? 0.0 : releasePagesPerS(e);
    const double SPEED   = g_strip.tape * PAGES_V * pageSize(MON, !tape.isPrimaryHorizontal());
    const double REACH   = std::clamp(SPEED * std::max<double>(g_projection->value(), 0.0), -MAX_PROJECTION_VIEWS * VIEW, MAX_PROJECTION_VIEWS * VIEW);
    const auto   START   = g_strip.startColumn.lock();
    const auto   AT_START = g_strip.shownColumn.lock();
    const auto   SHOWN   = algo->getColumnAtViewportCenter();

    const double LENGTH    = stripLength(*algo);
    const double HELD      = tape.getOffset();
    double       projected = HELD + REACH;
    if (fitsFocused() && LENGTH > VIEW)
        projected = std::clamp(projected, 0.0, LENGTH - VIEW);
    auto landed = algo->snapToProjectedOffset(projected / VIEW);
    if (SHOWN && landed == SHOWN && std::abs(PAGES_V) >= flickPagesPerS()) {
        if (const auto NEXT = flickedPast(*algo, SHOWN, sign(SPEED)))
            landed = NEXT;
    }

    const auto GOAL     = g_strip.startOffset;
    const auto WS       = g_strip.workspace.lock();
    const bool STRAIGHT = !g_strip.stretches;
    leaveStrip();
    const bool UNMOVED = landed && (landed == START || landed == AT_START);
    if (CANCELLED || UNMOVED) {
        tape.setOffset(GOAL);
        data.recalculate();
    } else if (landed)
        algo->focusColumn(landed);
    if (STRAIGHT)
        startLanding(WS, MON, *algo, HELD, SPEED);
}

void stripLandingStep(const PHLMONITOR& mon) {
    if (!g_landing || (landingShown() && g_landing->monitor.lock() != mon))
        return;
    auto* algo = landingShown() ? landingStrip() : nullptr;
    if (!algo) {
        finishLanding();
        return;
    }

    const double LEFT = g_landing->landing.step();
    if (LEFT == 0.0)
        finishLanding();
    else
        showLanding(g_landing->goal - LEFT);
}

void stripStop() {
    finishLanding();
    const auto WS   = g_strip.workspace.lock();
    auto*      algo = g_swipe.onStrip && g_swipe.active ? scrollingOf(WS) : nullptr;
    const bool SAME = sameAlgorithm(algo);
    leaveStrip();
    if (SAME)
        algo->snapToGrid();
}

}
