#pragma once

#include <QList>
#include <QObject>
#include <memory>
#include <optional>

#include "answer.h"
#include "ratestries.h"
#include "request.h"
#include "variablestore.h"
#include "words.h"

class Calculator;
class KnownVariable;
class NewestRequest;
class RatesDownload;
struct Calculation;

class Evaluator : public QObject
{
    Q_OBJECT
public:
    explicit Evaluator(NewestRequest &newest);
    ~Evaluator() override;

    void load();
    void unload();
    void answer(const Request &request);
    void store(const QString &name, const Request &request);
    void changeMemory(MemoryChange change, Request request);
    void deleteVariable(const QString &name);
    void setFetchesRates(bool fetches);

Q_SIGNALS:
    void answered(const Request &request, const Answer &answer);
    void variablesListed(const VariablesSnapshot &snapshot);
    void stored(const QString &name);
    void storeFailed(const QString &name, const QString &reason);
    void deleteFailed(const QString &reason);
    void wordsListed(const QList<Word> &words);
    void commitRenewed(const Answer &answer);

private:
    struct AnswerWithRates;

    std::optional<Calculation> calculate(const Request &request);
    Answer answerTo(const Request &request);
    Answer described(const Request &request, const Calculation &calculation) const;
    bool relistedAndSaved();
    void askForFreshRates(int sourcesUsed);
    void loadDownloadedRates(bool saved);
    void renewAnswerWithRates();

    NewestRequest &m_newest;
    std::unique_ptr<Calculator> m_calculator;
    KnownVariable *m_ans = nullptr;
    bool m_fetchesRates = true;
    RatesTries m_ratesTries;
    std::unique_ptr<RatesDownload> m_ratesDownload;
    std::unique_ptr<AnswerWithRates> m_answerWithRates;
};
