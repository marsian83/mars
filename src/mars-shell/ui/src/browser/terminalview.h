#pragma once

#include <QColor>
#include <QFont>
#include <QQuickPaintedItem>
#include <QStringList>
#include <QtQml/qqmlregistration.h>
#include <string>

class TerminalView : public QQuickPaintedItem
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(QStringList colours READ colours WRITE setColours NOTIFY lookChanged)
    Q_PROPERTY(QColor foreground READ foreground WRITE setForeground NOTIFY lookChanged)
    Q_PROPERTY(QColor background READ background WRITE setBackground NOTIFY lookChanged)
    Q_PROPERTY(QColor cursorColor READ cursorColor WRITE setCursorColor NOTIFY lookChanged)
    Q_PROPERTY(QString fontFamily READ fontFamily WRITE setFontFamily NOTIFY lookChanged)
    Q_PROPERTY(int pixelSize READ pixelSize WRITE setPixelSize NOTIFY lookChanged)
    Q_PROPERTY(int columns READ columns NOTIFY gridChanged)
    Q_PROPERTY(int lines READ lines NOTIFY gridChanged)
public:
    explicit TerminalView(QQuickItem *parent = nullptr);
    ~TerminalView() override;

    QStringList colours() const { return m_paletteNames; }
    void setColours(const QStringList &names);
    QColor foreground() const { return m_foreground; }
    void setForeground(const QColor &colour);
    QColor background() const { return m_background; }
    void setBackground(const QColor &colour);
    QColor cursorColor() const { return m_cursorColor; }
    void setCursorColor(const QColor &colour);
    QString fontFamily() const { return m_font.family(); }
    void setFontFamily(const QString &family);
    int pixelSize() const { return m_font.pixelSize(); }
    void setPixelSize(int size);
    int columns() const { return m_columns; }
    int lines() const { return m_lines; }

    void paint(QPainter *painter) override;

    static void frame(int id, const std::string &json);
    static void ended(int id);

Q_SIGNALS:
    void lookChanged();
    void gridChanged();
    void exited();

protected:
    void componentComplete() override;
    void geometryChange(const QRectF &now, const QRectF &before) override;
    void keyPressEvent(QKeyEvent *event) override;
    void wheelEvent(QWheelEvent *event) override;
    void mousePressEvent(QMouseEvent *event) override;
    void focusInEvent(QFocusEvent *event) override;
    void focusOutEvent(QFocusEvent *event) override;

private:
    struct Run
    {
        QString text;
        int fg;
        int bg;
        int flags;
    };
    QColor colourOf(int code, bool bold, bool foregroundSide) const;
    void measure();
    void closeWindow();

    int m_id = 0;
    bool m_opened = false;
    QStringList m_paletteNames;
    QList<QColor> m_palette;
    QColor m_foreground = QColor(230, 230, 230);
    QColor m_background = QColor(20, 20, 20);
    QColor m_cursorColor = QColor(230, 230, 230);
    QFont m_font;
    qreal m_cellWidth = 8;
    qreal m_cellHeight = 16;
    qreal m_ascent = 12;
    int m_columns = 0;
    int m_lines = 0;
    QList<QList<Run>> m_rows;
    int m_wheelRest = 0;
    int m_cursorX = 0;
    int m_cursorY = 0;
    bool m_cursorShown = true;
};
