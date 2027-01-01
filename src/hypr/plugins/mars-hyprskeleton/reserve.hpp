#pragma once
// Reservations: the layout slot kept for a launch, its card, and the claim by the window that opens.
#include "common.hpp"
#include "rules.hpp"
#include "cards.hpp"
#include "mars_hypr/open_place.hpp"

namespace mars_hyprskeleton {

class CPlaceholder : public Layout::ITarget {
  public:
    static SP<CPlaceholder> create(const std::string& token, const SP<SCard>& card, std::optional<float> columnWidth) {
        auto t    = SP<CPlaceholder>(new CPlaceholder(token, card, columnWidth));
        t->m_self = t;
        return t;
    }

    using ITarget::setPositionGlobal;

    Layout::eTargetType type() override {
        return Layout::TARGET_TYPE_GROUP;
    }

    void setPositionGlobal(const Layout::STargetBox& box, uint8_t flags) override;

    PHLWINDOW window() const override {
        return m_standIn.lock();
    }
    bool floating() override {
        return false;
    }
    void setFloating(bool) override {
        ;
    }
    std::expected<Layout::SGeometryRequested, Layout::eGeometryFailure> desiredGeometry() override {
        return std::unexpected(Layout::GEOMETRY_NO_DESIRED);
    }
    std::optional<Vector2D> minSize() override {
        return std::nullopt;
    }
    std::optional<Vector2D> maxSize() override {
        return std::nullopt;
    }
    void damageEntire() override {
        ;
    }
    void warpPositionSize() override;
    void resizeBy(const Vector2D& step, Layout::eRectCorner corner);
    void onUpdateSpace() override {
        ;
    }

    const std::string& token() const {
        return m_token;
    }
    SP<ITarget> self() {
        return m_self.lock();
    }
    const CBox& box() const {
        return m_lastBox;
    }
    std::optional<float> columnWidth() const {
        return m_columnWidth;
    }
    SP<SCard> card() const {
        return m_card.lock();
    }

  private:
    CPlaceholder(std::string token, const SP<SCard>& card, std::optional<float> columnWidth) : m_token(std::move(token)), m_card(card), m_columnWidth(columnWidth) {
        ;
    }
    std::string m_token;
    WP<SCard>   m_card;
    std::optional<float> m_columnWidth;
    PHLWINDOWREF m_standIn;
    bool        m_announced = false;
    CBox        m_lastBox;
};

struct SLaunch {
    std::string         workspace, icon, name, appClass, scope, caption, place;
    bool                mars = false;
    std::optional<CBox> from;
};

struct SReservation {
    std::string               token;
    Time::steady_tp           askedAt = Time::steadyNow();
    SLaunch                   launch;
    SP<CPlaceholder>          target;
    WP<SCard>                 card;
    std::optional<SPlacement> floating;
    CBox                      floatArea;
    bool                      lost = false;
    std::optional<std::regex> claim;
    bool                      held = false;
    PHLWORKSPACE              home;
    PHLWINDOWREF              focusedAtReserve;
    SP<CEventLoopTimer>       showTimer;

    PHLWORKSPACE workspace() const {
        if (held)
            return nullptr;
        if (target)
            return target->workspace();
        const auto CARD = card.lock();
        return CARD ? CARD->workspace.lock() : nullptr;
    }
    CBox box() const {
        if (target)
            return target->box();
        const auto CARD = card.lock();
        return CARD ? CARD->box : CBox{};
    }
};

inline std::vector<SReservation> g_reservations;
inline CHyprSignalListener       g_openEarlyListener;
inline CHyprSignalListener       g_workspaceRemovedListener;
inline UP<SEventLoopDoLaterLock> g_lostTidy;
inline UP<SEventLoopDoLaterLock> g_landingCheck;

struct SPlace {
    PHLWORKSPACE ws;
    SPlacement   plan;
    CBox         floatBox;
};

struct SNewWindow {
    std::string                appClass;
    pid_t                      pid = -1;
    std::optional<std::string> cgroup;
};

SReservation* find(const std::string& token);
bool placedAny();
void drop(const std::string& token, bool relayout);
bool isDwindle(const Layout::ITiledAlgorithm* algo);
bool isDwindle(const SP<Layout::CSpace>& space);
PHLWORKSPACE predictedWorkspace();
PHLWINDOW windowOf(const Desktop::Rule::CWindowRuleApplicator* rules);
bool launchedBy(const SReservation& r, SNewWindow& w);
const SReservation* reservationOf(const PHLWINDOW& w);
void lookAt(const std::string& workspace);
CBox boxAround(const Vector2D& point, const Vector2D& size, const PHLWORKSPACE& ws);
std::expected<SPlace, std::string> placeFor(const SLaunch& launch);
void show(const std::string& token, const SPlace& place, bool delayed);
void appear(const std::string& token);
void sendHome(Desktop::Rule::CWindowRuleApplicator* rules);
void onOpenEarly(PHLWINDOW w);
CBox keptOnScreen(const CBox& box, const CBox& area);
bool keepOnScreen(SCard& c, const CBox& area);
void refreshFloating();
void onWorkspaceRemoved();

}
