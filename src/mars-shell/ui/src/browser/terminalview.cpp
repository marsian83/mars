#include "terminalview.h"

#include <QFontMetricsF>
#include <QHash>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QKeyEvent>
#include <QPainter>
#include <QWheelEvent>
#include <emscripten.h>

#include "webdesktop.h"

namespace {

QHash<int, TerminalView *> &views()
{
    static QHash<int, TerminalView *> all;
    return all;
}

int g_nextId = 1;

enum Flag {
    Bold = 1,
    Italic = 2,
    Underline = 4,
    Inverse = 8,
    Dim = 16,
    Invisible = 32,
    Strike = 64
};

constexpr int kRgb = 0x1000000;
constexpr int kWheelPerLine = 40;

const char *keyName(int key)
{
    switch (key) {
    case Qt::Key_Up:
        return "Up";
    case Qt::Key_Down:
        return "Down";
    case Qt::Key_Left:
        return "Left";
    case Qt::Key_Right:
        return "Right";
    case Qt::Key_Home:
        return "Home";
    case Qt::Key_End:
        return "End";
    case Qt::Key_PageUp:
        return "PageUp";
    case Qt::Key_PageDown:
        return "PageDown";
    case Qt::Key_Insert:
        return "Insert";
    case Qt::Key_Delete:
        return "Delete";
    case Qt::Key_Backspace:
        return "Backspace";
    case Qt::Key_Tab:
        return "Tab";
    case Qt::Key_Backtab:
        return "Backtab";
    case Qt::Key_Return:
    case Qt::Key_Enter:
        return "Enter";
    case Qt::Key_Escape:
        return "Escape";
    case Qt::Key_F1:
        return "F1";
    case Qt::Key_F2:
        return "F2";
    case Qt::Key_F3:
        return "F3";
    case Qt::Key_F4:
        return "F4";
    case Qt::Key_F5:
        return "F5";
    case Qt::Key_F6:
        return "F6";
    case Qt::Key_F7:
        return "F7";
    case Qt::Key_F8:
        return "F8";
    case Qt::Key_F9:
        return "F9";
    case Qt::Key_F10:
        return "F10";
    case Qt::Key_F11:
        return "F11";
    case Qt::Key_F12:
        return "F12";
    default:
        return "";
    }
}

}

TerminalView::TerminalView(QQuickItem *parent) : QQuickPaintedItem(parent)
{
    setFlag(ItemAcceptsInputMethod, false);
    setFlag(ItemIsFocusScope, false);
    setActiveFocusOnTab(true);
    setAcceptedMouseButtons(Qt::LeftButton | Qt::MiddleButton | Qt::RightButton);
    setAntialiasing(true);
    m_font.setStyleHint(QFont::Monospace);
    m_font.setPixelSize(14);
    measure();
}

TerminalView::~TerminalView()
{
    views().remove(m_id);
    if (m_opened)
        EM_ASM({ globalThis.marsTerm &&globalThis.marsTerm.close($0); }, m_id);
}

void TerminalView::componentComplete()
{
    QQuickPaintedItem::componentComplete();
    m_id = g_nextId++;
    views().insert(m_id, this);
    measure();
    m_opened = true;
    EM_ASM(
        { globalThis.marsTerm &&globalThis.marsTerm.open($0, $1, $2); }, m_id,
        std::max(m_columns, 20), std::max(m_lines, 5));
}

void TerminalView::setColours(const QStringList &names)
{
    if (names == m_paletteNames)
        return;
    m_paletteNames = names;
    m_palette.clear();
    for (const QString &name : names)
        m_palette.append(QColor(name));
    update();
    Q_EMIT lookChanged();
}

void TerminalView::setForeground(const QColor &colour)
{
    if (colour == m_foreground)
        return;
    m_foreground = colour;
    update();
    Q_EMIT lookChanged();
}

void TerminalView::setBackground(const QColor &colour)
{
    if (colour == m_background)
        return;
    m_background = colour;
    update();
    Q_EMIT lookChanged();
}

void TerminalView::setCursorColor(const QColor &colour)
{
    if (colour == m_cursorColor)
        return;
    m_cursorColor = colour;
    update();
    Q_EMIT lookChanged();
}

void TerminalView::setFontFamily(const QString &family)
{
    if (family == m_font.family())
        return;
    m_font.setFamilies({family, QStringLiteral("Noto Sans Symbols 2")});
    measure();
    Q_EMIT lookChanged();
}

void TerminalView::setPixelSize(int size)
{
    if (size == m_font.pixelSize() || size <= 0)
        return;
    m_font.setPixelSize(size);
    measure();
    Q_EMIT lookChanged();
}

void TerminalView::measure()
{
    const QFontMetricsF metrics(m_font);
    m_cellWidth = std::max<qreal>(1, metrics.horizontalAdvance(QLatin1Char('M')));
    m_cellHeight = std::max<qreal>(1, std::ceil(metrics.height() * 1.15));
    m_ascent = metrics.ascent() + (m_cellHeight - metrics.height()) / 2;
    const int columns = std::max(1, int(width() / m_cellWidth));
    const int lines = std::max(1, int(height() / m_cellHeight));
    if (columns != m_columns || lines != m_lines) {
        m_columns = columns;
        m_lines = lines;
        Q_EMIT gridChanged();
        if (m_opened && width() > 0 && height() > 0)
            EM_ASM(
                { globalThis.marsTerm &&globalThis.marsTerm.resize($0, $1, $2); }, m_id, m_columns,
                m_lines);
    }
    update();
}

void TerminalView::geometryChange(const QRectF &now, const QRectF &before)
{
    QQuickPaintedItem::geometryChange(now, before);
    if (now.size() != before.size())
        measure();
}

QColor TerminalView::colourOf(int code, bool bold, bool foregroundSide) const
{
    if (code < 0)
        return foregroundSide ? m_foreground : QColor();
    if (code >= kRgb)
        return QColor::fromRgb(QRgb(code & 0xffffff));
    if (code < 16) {
        int index = code;
        if (bold && foregroundSide && index < 8)
            index += 8;
        return index < m_palette.size() ? m_palette[index] : m_foreground;
    }
    if (code < 232) {
        const int cube = code - 16;
        auto level = [](int v) { return v == 0 ? 0 : 55 + v * 40; };
        return QColor(level(cube / 36), level((cube / 6) % 6), level(cube % 6));
    }
    const int grey = 8 + (code - 232) * 10;
    return QColor(grey, grey, grey);
}

void TerminalView::paint(QPainter *painter)
{
    painter->setRenderHint(QPainter::TextAntialiasing, true);
    for (int y = 0; y < m_rows.size() && y < m_lines; ++y) {
        int column = 0;
        const qreal top = y * m_cellHeight;
        for (const Run &run : std::as_const(m_rows[y])) {
            const bool inverse = run.flags & Inverse;
            QColor fg = colourOf(run.fg, run.flags & Bold, true);
            QColor bg = colourOf(run.bg, false, false);
            if (inverse) {
                const QColor wasFg = fg;
                fg = bg.isValid() ? bg : m_background;
                bg = wasFg;
            }
            if (run.flags & Dim)
                fg.setAlphaF(fg.alphaF() * 0.6);
            const int cells = int(run.text.size());
            const QRectF box(column * m_cellWidth, top, cells * m_cellWidth, m_cellHeight);
            if (bg.isValid())
                painter->fillRect(box.adjusted(0, 0, 0.5, 0.5), bg);
            if (!(run.flags & Invisible) && !run.text.trimmed().isEmpty()) {
                QFont font = m_font;
                font.setBold(run.flags & Bold);
                font.setItalic(run.flags & Italic);
                font.setUnderline(run.flags & Underline);
                font.setStrikeOut(run.flags & Strike);
                painter->setFont(font);
                painter->setPen(fg);
                int from = 0;
                const QString &text = run.text;
                for (int i = 0; i <= text.size(); ++i) {
                    const bool plain = i < text.size() && text[i].unicode() < 0x80;
                    if (plain)
                        continue;
                    if (i > from)
                        painter->drawText(QPointF((column + from) * m_cellWidth, top + m_ascent),
                                          text.mid(from, i - from));
                    int units = 1;
                    if (i < text.size() && text[i].isHighSurrogate() && i + 1 < text.size())
                        units = 2;
                    if (i < text.size() && !text[i].isSpace() && text[i].unicode() != 0x2060)
                        painter->drawText(QPointF((column + i) * m_cellWidth, top + m_ascent),
                                          text.mid(i, units));
                    i += units - 1;
                    from = i + 1;
                }
            }
            column += cells;
        }
    }
    if (m_cursorShown && m_cursorY < m_lines) {
        const QRectF cell(m_cursorX * m_cellWidth, m_cursorY * m_cellHeight, m_cellWidth,
                          m_cellHeight);
        if (hasActiveFocus()) {
            painter->fillRect(cell, m_cursorColor);
        } else if (!hasActiveFocus()) {
            painter->setPen(QPen(m_cursorColor, 1));
            painter->setBrush(Qt::NoBrush);
            painter->drawRect(cell.adjusted(0.5, 0.5, -0.5, -0.5));
        }
    }
}

void TerminalView::frame(int id, const std::string &json)
{
    TerminalView *view = views().value(id);
    if (!view)
        return;
    const QJsonObject message = QJsonDocument::fromJson(QByteArray::fromStdString(json)).object();
    const int lines = message.value(QStringLiteral("n")).toInt(view->m_lines);
    if (view->m_rows.size() != lines)
        view->m_rows.resize(lines);
    const QJsonObject rows = message.value(QStringLiteral("r")).toObject();
    for (auto it = rows.constBegin(); it != rows.constEnd(); ++it) {
        const int y = it.key().toInt();
        if (y < 0 || y >= lines)
            continue;
        QList<Run> runs;
        for (const QJsonValue &value : it.value().toArray()) {
            const QJsonArray run = value.toArray();
            runs.append({run.at(0).toString(), run.at(1).toInt(-1), run.at(2).toInt(-1),
                         run.at(3).toInt()});
        }
        view->m_rows[y] = runs;
    }
    const QJsonArray cursor = message.value(QStringLiteral("c")).toArray();
    if (cursor.size() >= 3) {
        view->m_cursorX = cursor.at(0).toInt();
        view->m_cursorY = cursor.at(1).toInt();
        view->m_cursorShown = cursor.at(2).toBool();
    }
    view->update();
}

void TerminalView::ended(int id)
{
    if (TerminalView *view = views().value(id)) {
        view->m_opened = false;
        Q_EMIT view->exited();
        view->closeWindow();
    }
}

void TerminalView::closeWindow()
{
    WebDesktop *desktop = WebDesktop::instance();
    for (QQuickItem *at = this; at; at = at->parentItem()) {
        if (desktop->spaceOf(at)) {
            desktop->requestClose(at);
            return;
        }
    }
}

void TerminalView::keyPressEvent(QKeyEvent *event)
{
    const Qt::KeyboardModifiers mods = event->modifiers();
    const int bits = (mods & Qt::ShiftModifier ? 1 : 0) | (mods & Qt::AltModifier ? 2 : 0) |
                     (mods & Qt::ControlModifier ? 4 : 0);
    const int key = event->key();
    if ((mods & Qt::ControlModifier) && key == Qt::Key_V) {
        EM_ASM({ globalThis.marsTerm &&globalThis.marsTerm.paste($0); }, m_id);
        event->accept();
        return;
    }
    QByteArray text;
    const char *name = keyName(key);
    if (!*name) {
        if ((mods & Qt::ControlModifier) && key >= Qt::Key_A && key <= Qt::Key_Z)
            text = QByteArray(1, char(key - Qt::Key_A + 1));
        else if ((mods & Qt::ControlModifier) && key == Qt::Key_Space)
            text = QByteArray(1, '\0');
        else if ((mods & Qt::ControlModifier) && key == Qt::Key_BracketLeft)
            text = QByteArray(1, '\x1b');
        else if ((mods & Qt::ControlModifier) && key == Qt::Key_Backslash)
            text = QByteArray(1, '\x1c');
        else if ((mods & Qt::ControlModifier) && key == Qt::Key_BracketRight)
            text = QByteArray(1, '\x1d');
        else if ((mods & Qt::ControlModifier) && key == Qt::Key_Slash)
            text = QByteArray(1, '\x1f');
        else
            text = event->text().toUtf8();
        if (text.isEmpty()) {
            QQuickPaintedItem::keyPressEvent(event);
            return;
        }
        if (mods & Qt::AltModifier)
            text.prepend('\x1b');
    }
    EM_ASM(
        {
            globalThis.marsTerm &&globalThis.marsTerm.key($0, UTF8ToString($1), $2,
                                                          UTF8ToString($3, $4, true));
        },
        m_id, name, bits, text.constData(), int(text.size()));
    event->accept();
}

void TerminalView::wheelEvent(QWheelEvent *event)
{
    m_wheelRest -= event->angleDelta().y();
    const int steps = m_wheelRest / kWheelPerLine;
    m_wheelRest %= kWheelPerLine;
    if (steps != 0)
        EM_ASM({ globalThis.marsTerm &&globalThis.marsTerm.wheel($0, $1); }, m_id, steps);
    event->accept();
}

void TerminalView::mousePressEvent(QMouseEvent *event)
{
    forceActiveFocus(Qt::MouseFocusReason);
    if (event->button() == Qt::MiddleButton)
        EM_ASM({ globalThis.marsTerm &&globalThis.marsTerm.paste($0); }, m_id);
    event->accept();
}

void TerminalView::focusInEvent(QFocusEvent *event)
{
    QQuickPaintedItem::focusInEvent(event);
    update();
}

void TerminalView::focusOutEvent(QFocusEvent *event)
{
    QQuickPaintedItem::focusOutEvent(event);
    update();
}
