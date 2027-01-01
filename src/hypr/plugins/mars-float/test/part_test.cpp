#include "../part.hpp"

#include <cstdio>

using namespace mars_float;
using Hyprutils::Math::CBox;
using Hyprutils::Math::Vector2D;

namespace {

    int  g_failures = 0;

    void check(const char* what, bool ok) {
        if (ok)
            return;
        std::printf("FAIL %s\n", what);
        ++g_failures;
    }

    constexpr double GAP = 6;
    const CBox       SCREEN{0, 0, 1920, 1080};
    const CBox       AREA{8, 40, 1904, 1032};
    const SPart      LEFT{eSide::LEFT, eRows::BOTH};
    const SPart      RIGHT{eSide::RIGHT, eRows::BOTH};

    CBox             at(const SPart& part, const SSplit& split = {}) {
        return boxOf(part, split, AREA, GAP);
    }

    void halvesFillTheArea() {
        const auto L = at(LEFT), R = at(RIGHT);
        check("the left half starts at the area", L.x == AREA.x && L.y == AREA.y && L.h == AREA.h);
        check("one gap between the halves", R.x - (L.x + L.w) == GAP);
        check("the right half ends with the area", R.x + R.w == AREA.x + AREA.w);
        const auto T = at({eSide::RIGHT, eRows::TOP}), B = at({eSide::RIGHT, eRows::BOTTOM});
        check("one gap between the quarters", B.y - (T.y + T.h) == GAP);
        check("the bottom quarter ends with the area", B.y + B.h == AREA.y + AREA.h);
        check("a quarter is as wide as its half", T.x == R.x && T.w == R.w);
        const SSplit ODD{.across = 0.3777};
        check("no odd pixel is lost", at(LEFT, ODD).w + GAP + at(RIGHT, ODD).w == AREA.w);
    }

    void namesGoBothWays() {
        for (const auto rows : {eRows::BOTH, eRows::TOP, eRows::BOTTOM})
            for (const auto side : {eSide::LEFT, eSide::RIGHT})
                check("a part is found by its name", partNamed(nameOf({side, rows})) == SPart{side, rows});
        check("a quarter's name", nameOf({eSide::RIGHT, eRows::BOTTOM}) == "right-bottom");
        check("no such part", !partNamed("whole") && !partNamed(""));
    }

    void pullingAnEdge() {
        auto box = at(LEFT);
        box.w += 200;
        const auto WIDER = pulledTo(LEFT, {}, box, AREA, GAP);
        check("the left half pulled wider", std::abs(at(LEFT, WIDER).w - box.w) < 1);
        auto right = at(RIGHT);
        right.x += 200;
        right.w -= 200;
        check("the right half pulled narrower agrees", std::abs(pulledTo(RIGHT, {}, right, AREA, GAP).across - WIDER.across) < 0.001);
        box.w = 3000;
        check("never past the smallest share", pulledTo(LEFT, {}, box, AREA, GAP).across == 1 - SMALLEST_SHARE);
        auto low = at({eSide::LEFT, eRows::TOP});
        low.h += 100;
        const auto DOWN = pulledTo({eSide::LEFT, eRows::TOP}, {}, low, AREA, GAP);
        check("a quarter pulled taller", std::abs(at({eSide::LEFT, eRows::TOP}, DOWN).h - low.h) < 1);
        check("  only on its own side", DOWN.down[1] == 0.5);
        auto moved = at(LEFT);
        moved.x += 40;
        moved.w -= 40;
        check("pulling the inner edge moves that one only", edgeMoved(LEFT, eEdges::INNER, at(LEFT), box, 2) && !edgeMoved(LEFT, eEdges::OUTER, at(LEFT), box, 2));
        check("pulling the outer edge likewise", !edgeMoved(LEFT, eEdges::INNER, at(LEFT), moved, 2) && edgeMoved(LEFT, eEdges::OUTER, at(LEFT), moved, 2));
        auto corner = box;
        corner.h -= 30;
        check("a corner moves both", edgeMoved(LEFT, eEdges::INNER, at(LEFT), corner, 2) && edgeMoved(LEFT, eEdges::OUTER, at(LEFT), corner, 2));
    }

    std::optional<Wish> pointed(double x, double y) {
        return wishAt(Vector2D{x, y}, SCREEN, AREA, 24, 0);
    }

    void edges() {
        check("the middle asks for nothing", !pointed(960, 500));
        check("the left edge", pointed(2, 500) == Wish{LEFT});
        check("the right edge", pointed(1919, 500) == Wish{RIGHT});
        check("a top corner", pointed(1919, 60) == Wish{SPart{eSide::RIGHT, eRows::TOP}});
        check("a bottom corner", pointed(0, 1079) == Wish{SPart{eSide::LEFT, eRows::BOTTOM}});
        check("the bar", pointed(960, 10) == Wish{SWhole{}});
        check("the bottom asks for nothing", !pointed(960, 1079));
        check("another screen asks for nothing", !pointed(-3, 500));
    }

    SChoice pressed(SChoice from, std::initializer_list<eArrow> arrows) {
        for (const auto ARROW : arrows)
            from = step(from, ARROW);
        return from;
    }

    void arrows() {
        using enum eArrow;
        const SChoice FREE{SOwnPlace{}, {}};
        check("left", pressed(FREE, {eArrow::LEFT}).wish == Wish{::LEFT});
        check("left twice: two thirds", std::abs(pressed(FREE, {eArrow::LEFT, eArrow::LEFT}).split.across - 2.0 / 3) < 0.001);
        check("three times: a third", std::abs(pressed(FREE, {eArrow::LEFT, eArrow::LEFT, eArrow::LEFT}).split.across - 1.0 / 3) < 0.001);
        check("four times: a half", pressed(FREE, {eArrow::LEFT, eArrow::LEFT, eArrow::LEFT, eArrow::LEFT}).split.across == 0.5);
        const auto WIDE_RIGHT = pressed(FREE, {eArrow::RIGHT, eArrow::RIGHT});
        check("right twice: two thirds on the right", std::abs(WIDE_RIGHT.split.across - 1.0 / 3) < 0.001 && WIDE_RIGHT.wish == Wish{::RIGHT});
        check("then left: the other side", pressed(WIDE_RIGHT, {eArrow::LEFT}).wish == Wish{::LEFT});
        check("a quarter", pressed(FREE, {eArrow::LEFT, UP}).wish == Wish{SPart{eSide::LEFT, eRows::TOP}});
        check("a quarter changes side", pressed(FREE, {eArrow::LEFT, DOWN, eArrow::RIGHT}).wish == Wish{SPart{eSide::RIGHT, eRows::BOTTOM}});
        check("and is a half again", pressed(FREE, {eArrow::LEFT, DOWN, UP}).wish == Wish{::LEFT});
        check("up: the whole screen", pressed(FREE, {UP}).wish == Wish{SWhole{}});
        check("up, up from a half too", pressed(FREE, {eArrow::LEFT, UP, UP}).wish == Wish{SWhole{}});
        check("down from it: its own place", pressed(FREE, {UP, DOWN}).wish == Wish{SOwnPlace{}});
        check("down, down from a half too", pressed(FREE, {eArrow::LEFT, DOWN, DOWN}).wish == Wish{SOwnPlace{}});
    }

}

int main() {
    halvesFillTheArea();
    namesGoBothWays();
    pullingAnEdge();
    edges();
    arrows();
    std::printf(g_failures ? "%d failed\n" : "part: all passed\n", g_failures);
    return g_failures != 0;
}
