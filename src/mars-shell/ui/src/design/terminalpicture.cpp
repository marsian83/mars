#include "terminalpicture.h"

#include "theme.h"

#include <QFontDatabase>
#include <QFontMetricsF>
#include <QQuickWindow>
#include <QRawFont>
#include <QSGRectangleNode>
#include <QSGTextNode>
#include <QTextLayout>
#include <algorithm>
#include <iterator>
#include <string>

using namespace Qt::StringLiterals;

namespace {
struct PictureNode final : QSGNode
{
    QSGNode *cursor = nullptr;
};

constexpr double kDefaultPixels = 13;
constexpr int kWideCells = 2;
constexpr double kCursorMarkPixels = 2;
constexpr qsizetype kText = 0, kInk = 1, kGround = 2, kStyle = 3, kFace = 4;
const QString kRolePrefix = u"terminal_"_s;
const QString kOwnInk = u"terminal_fg"_s;
const QString kCursor = u"terminal_cursor"_s;
const QString kCursorText = u"terminal_cursor_text"_s;
const QString kBlock = u"block"_s;
const QString kUnderline = u"underline"_s;

bool loadSymbolFaces()
{
    const bool regular =
        QFontDatabase::addApplicationFont(u":/fonts/PromptSymbols-Regular.ttf"_s) >= 0;
    const bool bold = QFontDatabase::addApplicationFont(u":/fonts/PromptSymbols-Bold.ttf"_s) >= 0;
    return regular && bold;
}

QString roleOf(const QVariant &slot)
{
    if (slot.isNull())
        return {};
    if (slot.typeId() == QMetaType::QString)
        return kRolePrefix + slot.toString();
    return kRolePrefix + QString::number(slot.toInt());
}

struct Gap
{
    int end = -1;
    int length = 0;
};

Gap widestGap(const QList<bool> &blank)
{
    Gap widest;
    int length = 0;
    for (int cell = 0; cell < blank.size(); ++cell) {
        if (blank[cell]) {
            ++length;
            continue;
        }
        if (length >= 2 && length >= widest.length && cell > length)
            widest = {cell, length};
        length = 0;
    }
    return widest;
}

bool covers(const QRawFont &font, const QString &text)
{
    const auto codePoints = text.toUcs4();
    return std::all_of(codePoints.begin(), codePoints.end(),
                       [&font](char32_t codePoint) { return font.supportsCharacter(codePoint); });
}

}

TerminalPicture::TerminalPicture(QQuickItem *parent)
    : QQuickItem(parent)
    , m_pixelSize(kDefaultPixels)
    , m_cursorShape(kBlock)
{
    static const bool symbolFacesLoaded = loadSymbolFaces();
    Q_UNUSED(symbolFacesLoaded);
    setFlag(ItemHasContents);
    setClip(true);
    connect(Theme::instance(), &Theme::changed, this, [this] { repaint(); });
}

void TerminalPicture::setLines(const QVariantList &lines)
{
    if (lines == m_lines)
        return;
    m_lines = lines;
    layOut();
    Q_EMIT linesChanged();
}

void TerminalPicture::setRows(int rows)
{
    if (rows == m_shownRows)
        return;
    m_shownRows = rows;
    fitHeight();
    Q_EMIT rowsChanged();
}

void TerminalPicture::setColumns(int columns)
{
    if (columns == m_columns)
        return;
    m_columns = columns;
    layOut();
    Q_EMIT columnsChanged();
}

void TerminalPicture::setCodeFont(const QString &family)
{
    if (family == m_codeFont)
        return;
    m_codeFont = family;
    layOut();
    Q_EMIT codeFontChanged();
}

void TerminalPicture::setEmojiFont(const QString &family)
{
    if (family == m_emojiFont)
        return;
    m_emojiFont = family;
    layOut();
    Q_EMIT emojiFontChanged();
}

void TerminalPicture::setInset(double inset)
{
    if (inset == m_inset)
        return;
    m_inset = inset;
    fitHeight();
    repaint();
    Q_EMIT insetChanged();
}

void TerminalPicture::setPixelSize(double pixels)
{
    if (pixels == m_pixelSize || pixels <= 0)
        return;
    m_pixelSize = pixels;
    layOut();
    Q_EMIT pixelSizeChanged();
}

void TerminalPicture::setCursorShape(const QString &shape)
{
    if (shape == m_cursorShape)
        return;
    m_cursorShape = shape;
    repaint();
    Q_EMIT cursorShapeChanged();
}

void TerminalPicture::setCursorLit(bool lit)
{
    if (lit == m_cursorLit)
        return;
    m_cursorLit = lit;
    update();
    Q_EMIT cursorLitChanged();
}

void TerminalPicture::setSuggestions(bool shown)
{
    if (shown == m_suggestions)
        return;
    m_suggestions = shown;
    repaint();
    Q_EMIT suggestionsChanged();
}

void TerminalPicture::setColours(bool shown)
{
    if (shown == m_colours)
        return;
    m_colours = shown;
    repaint();
    Q_EMIT coloursChanged();
}

QFont TerminalPicture::cellFont(const QString &family) const
{
    QFont font(family);
    font.setPixelSize(qRound(m_pixelSize));
    font.setHintingPreference(QFont::PreferNoHinting);
    font.setKerning(false);
    return font;
}

TerminalPicture::Run TerminalPicture::runFrom(const QVariantList &recorded, int column,
                                              const QRawFont &code) const
{
    const QString style = recorded.value(kStyle).toString();
    const QString face = recorded.value(kFace).toString();
    const bool emoji = style.contains(u'e');
    Run run;
    run.text = recorded.value(kText).toString();
    run.column = column;
    run.cellWidth = emoji ? kWideCells : 1;
    run.cells = int(run.text.toUcs4().size()) * run.cellWidth;
    run.ink = roleOf(recorded.value(kInk));
    if (run.ink.isEmpty())
        run.ink = kOwnInk;
    run.ground = roleOf(recorded.value(kGround));
    run.cursor = style.contains(u'c');
    run.typed = style.contains(u't');
    run.suggested = style.contains(u's');
    QString family = m_codeFont;
    if (emoji)
        family = m_emojiFont;
    else if (!face.isEmpty() && !covers(code, run.text))
        family = face;
    run.drawn = family == m_codeFont ? Drawn::AsRun : Drawn::CellByCell;
    run.font = cellFont(family);
    run.font.setBold(style.contains(u'b'));
    run.font.setItalic(style.contains(u'i'));
    run.font.setUnderline(style.contains(u'u'));
    return run;
}

TerminalPicture::Row TerminalPicture::rowFrom(const QVariantList &line, const QRawFont &code) const
{
    std::vector<QVariantList> recorded;
    QList<bool> blank;
    for (const QVariant &each : line) {
        QVariantList run = each.toList();
        const bool emoji = run.value(kStyle).toString().contains(u'e');
        for (const char32_t codePoint : run.value(kText).toString().toUcs4()) {
            blank.append(codePoint == U' ' && run.value(kGround).isNull() && !emoji);
            if (emoji)
                blank.append(false);
        }
        recorded.push_back(std::move(run));
    }
    Row row;
    if (m_columns > 0 && blank.size() >= m_columns - 1) {
        const Gap gap = widestGap(blank);
        row.rightFrom = gap.end;
        row.gap = gap.length;
    }
    int column = 0;
    for (QVariantList &run : recorded) {
        const std::u32string codePoints = run.value(kText).toString().toStdU32String();
        const int cut = row.rightFrom - column;
        if (cut > 0 && cut < std::ssize(codePoints) &&
            !run.value(kStyle).toString().contains(u'e')) {
            QVariantList left = run;
            left[kText] = QString::fromStdU32String(codePoints.substr(0, cut));
            row.runs.push_back(runFrom(left, column, code));
            column += row.runs.back().cells;
            run[kText] = QString::fromStdU32String(codePoints.substr(cut));
        }
        row.runs.push_back(runFrom(run, column, code));
        column += row.runs.back().cells;
    }
    return row;
}

void TerminalPicture::layOut()
{
    const QFont codeFont = cellFont(m_codeFont);
    const QFontMetricsF metrics(codeFont);
    m_cellWidth = metrics.horizontalAdvance(u'M');
    m_cellHeight = metrics.height();
    m_baseline = metrics.ascent();
    const QRawFont code = QRawFont::fromFont(codeFont);
    m_rows.clear();
    for (const QVariant &line : std::as_const(m_lines))
        m_rows.push_back(rowFrom(line.toList(), code));
    fitHeight();
    repaint();
}

int TerminalPicture::rightShift(const Row &row) const
{
    if (row.rightFrom < 0)
        return 0;
    const int shown = int((width() - 2 * m_inset) / m_cellWidth);
    return std::max(shown - m_columns, 1 - row.gap);
}

void TerminalPicture::fitHeight()
{
    const auto shown = std::max(m_rows.size(), std::size_t(std::max(m_shownRows, 0)));
    setImplicitHeight(double(shown) * m_cellHeight + 2 * m_inset);
}

void TerminalPicture::addText(QSGNode *root, const QString &text, const QFont &font,
                              const QColor &ink, QPointF baselineStart) const
{
    QTextLayout layout(text, font);
    layout.beginLayout();
    QTextLine line = layout.createLine();
    layout.endLayout();
    QSGTextNode *node = window()->createTextNode();
    node->setRenderType(QSGTextNode::NativeRendering);
    node->setColor(ink);
    node->addTextLayout(baselineStart - QPointF(0, line.ascent()), &layout);
    root->appendChildNode(node);
}

void TerminalPicture::addFill(QSGNode *root, const QRectF &area, const QString &role) const
{
    QSGRectangleNode *fill = window()->createRectangleNode();
    fill->setRect(area);
    fill->setColor(Theme::instance()->color(role));
    root->appendChildNode(fill);
}

QRectF TerminalPicture::cursorMark(const QRectF &cells) const
{
    if (m_cursorShape == kUnderline)
        return QRectF(cells.x(), cells.bottom() - kCursorMarkPixels, cells.width(),
                      kCursorMarkPixels);
    return QRectF(cells.x(), cells.y(), kCursorMarkPixels, cells.height());
}

void TerminalPicture::addCells(QSGNode *root, const Run &run, const QRectF &cells,
                               const QColor &ink) const
{
    QFont font = run.font;
    if (run.typed && !m_colours)
        font.setUnderline(false);
    const double baseline = cells.y() + m_baseline;
    if (run.drawn == Drawn::AsRun) {
        addText(root, run.text, font, ink, QPointF(cells.x(), baseline));
        return;
    }
    const QFontMetricsF metrics(font);
    double left = cells.x();
    const double room = run.cellWidth * m_cellWidth;
    for (const char32_t codePoint : run.text.toUcs4()) {
        const QString glyph = QString::fromUcs4(&codePoint, 1);
        addText(root, glyph, font, ink,
                QPointF(left + (room - metrics.horizontalAdvance(glyph)) / 2, baseline));
        left += room;
    }
}

void TerminalPicture::addRun(QSGNode *root, const Run &run, int row, int shift) const
{
    const QRectF cells(m_inset + (run.column + shift) * m_cellWidth, m_inset + row * m_cellHeight,
                       run.cells * m_cellWidth, m_cellHeight);
    const bool cursor = run.cursor && m_cursorLit;
    const bool block = cursor && m_cursorShape == kBlock;
    const QString ground = block ? kCursor : run.ground;
    if (!ground.isEmpty())
        addFill(root, cells, ground);
    if (!run.suggested || m_suggestions) {
        QString role = run.typed && !m_colours ? kOwnInk : run.ink;
        if (block)
            role = kCursorText;
        addCells(root, run, cells, Theme::instance()->color(role));
    }
    if (cursor && !block)
        addFill(root, cursorMark(cells), kCursor);
}

QSGNode *TerminalPicture::updatePaintNode(QSGNode *oldNode, UpdatePaintNodeData *)
{
    const bool all = !oldNode || m_stale;
    if (all)
        delete oldNode;
    auto *picture = all ? new PictureNode : static_cast<PictureNode *>(oldNode);
    delete picture->cursor;
    picture->cursor = new QSGNode;
    for (std::size_t index = 0; index < m_rows.size(); ++index) {
        const Row &row = m_rows[index];
        const int shift = rightShift(row);
        for (const Run &run : row.runs) {
            const bool right = row.rightFrom >= 0 && run.column >= row.rightFrom;
            if (all || run.cursor)
                addRun(run.cursor ? picture->cursor : picture, run, int(index), right ? shift : 0);
        }
    }
    picture->appendChildNode(picture->cursor);
    m_stale = false;
    return picture;
}

void TerminalPicture::repaint()
{
    m_stale = true;
    update();
}

void TerminalPicture::geometryChange(const QRectF &newGeometry, const QRectF &oldGeometry)
{
    QQuickItem::geometryChange(newGeometry, oldGeometry);
    if (newGeometry.width() != oldGeometry.width())
        repaint();
}
