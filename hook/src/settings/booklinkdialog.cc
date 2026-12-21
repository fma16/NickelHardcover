#include <QDateTime>
#include <QHBoxLayout>
#include <QVBoxLayout>

#include <NickelHook.h>

#include "../editions/editionsdialog.h"
#include "../search/searchdialog.h"
#include "../settings.h"
#include "../widgets/label.h"
#include "booklinkdialog.h"
#include "staticrow.h"

bool BookLinkDialog::isStale(const QString &contentId, bool readwise, const QVariantMap &link) {
  return Settings::getInstance()->getLinkedId(contentId, readwise) != link.value("linked_id").toString();
}

QString BookLinkDialog::summary(const QString &contentId, bool readwise) {
  QVariantMap link = Settings::getInstance()->getBookLink(contentId, readwise);
  if (link.isEmpty())
    return "not synced yet";

  QStringList parts = {link.value("title", "Untitled").toString()};
  QString edition = QStringList({link.value("format").toString(), link.value("release_date").toString().left(4)})
                        .join(" ")
                        .trimmed();
  if (!edition.isEmpty())
    parts.append(edition);

  QString text = parts.join(" • ");
  if (isStale(contentId, readwise, link))
    text.append(" (link changed, sync to update)");
  return text;
}

BookLinkDialog::BookLinkDialog(const QString &contentId, bool readwise)
    : Dialog(readwise ? "Readwise Books link" : "Hardcover link"), contentId(contentId), readwise(readwise),
      link(Settings::getInstance()->getBookLink(contentId, readwise)) {
  setStyleSheet(R"(
    [qApp_deviceIsTrilogy=true] BookLinkDialog {
      margin: 0 36px 12px;
    }
    [qApp_deviceIsPhoenix=true] BookLinkDialog {
      margin: 0 48px 16px;
    }
    [qApp_deviceIsDragon=true] BookLinkDialog {
      margin: 0 66px 22px;
    }
    [qApp_deviceIsStorm=true] BookLinkDialog {
      margin: 0 75px 25px;
    }
    [qApp_deviceIsDaylight=true] BookLinkDialog {
      margin: 0 84px 28px;
    }

    [qApp_deviceIsTrilogy=true] StaticRow {
      padding: 12px 0;
    }
    [qApp_deviceIsPhoenix=true] StaticRow {
      padding: 16px 0;
    }
    [qApp_deviceIsDragon=true] StaticRow {
      padding: 22px 0;
    }
    [qApp_deviceIsStorm=true] StaticRow {
      padding: 25px 0;
    }
    [qApp_deviceIsDaylight=true] StaticRow {
      padding: 28px 0;
    }

    StaticRow {
      border-top: 1px solid black;
    }
  )");

  QObject::connect(dialog, SIGNAL(backTapped()), dialog, SLOT(deleteLater()));

  QVBoxLayout *layout = new QVBoxLayout(this);
  layout->setContentsMargins(0, 0, 0, 0);
  layout->setSpacing(0);

  Settings *settings = Settings::getInstance();
  QString linkedId = settings->getLinkedId(contentId, readwise);

  if (link.isEmpty()) {
    Label *empty = new Label(
        Label::Medium, linkedId.isEmpty()
                           ? "This book has not been synced yet. Sync it to see where it is linked."
                           : QString("Linked manually to ID %1. Sync this book to see its details.").arg(linkedId));
    empty->setWordWrap(true);
    layout->addWidget(empty);
  } else {
    Label *title = new Label(Label::Large, link.value("title", "Untitled").toString());
    title->setWordWrap(true);
    layout->addWidget(title);
    Label *author = new Label(Label::Small, link.value("author").toString());
    author->setWordWrap(true);
    layout->addWidget(author);
    layout->addSpacing(author->sizeHint().height() / 2);

    const QList<QPair<QString, QString>> rows = {
        {"Format", "format"},
        {"Publisher", "publisher"},
        {"Published", "release_date"},
        {"ISBN/ASIN", "isbn"},
        {readwise ? "Readwise book ID" : "Hardcover book ID", "book_id"},
        {"Edition ID", "edition_id"},
    };
    for (const QPair<QString, QString> &row : rows) {
      QString value = link.value(row.second).toString();
      if (!value.isEmpty())
        layout->addWidget(new StaticRow(row.first, value, false));
    }

    QString how = !link.value("linked_id").toString().isEmpty() ? "Manually"
                  : readwise                                    ? "Automatically"
                                                                : "Automatically, by ISBN/ASIN";
    layout->addWidget(new StaticRow("Linked", how, false));

    int progress = settings->getLastProgress(contentId, readwise, -1);
    if (progress >= 0)
      layout->addWidget(new StaticRow("Last synced progress", QString("%1%").arg(progress), false));

    QDateTime savedAt = QDateTime::fromString(link.value("saved_at").toString(), Qt::ISODate);
    if (savedAt.isValid())
      layout->addWidget(
          new StaticRow("Details saved", savedAt.toLocalTime().toString(Qt::DefaultLocaleShortDate), false));

    if (isStale(contentId, readwise, link)) {
      Label *note = new Label(Label::Small, "The link changed after these details were saved. Sync this book to "
                                            "update them.");
      note->setWordWrap(true);
      layout->addWidget(note);
    }
  }

  // Each service keeps its own link, so the buttons act only on the service shown.
  if (settings->isSignedIn(readwise)) {
    layout->addSpacing(fontMetrics().height());
    QHBoxLayout *row = new QHBoxLayout();
    row->setContentsMargins(0, 0, 0, 0);
    row->setSpacing(fontMetrics().height());
    layout->addLayout(row);
    buttons = row;

    if (!readwise && link.contains("book_id"))
      addButton("Change edition", SLOT(changeEdition()));
    if (linkedId.isEmpty())
      addButton(link.isEmpty() ? "Link book" : "Link another book", SLOT(linkAnother()));
    else
      addButton("Unlink", SLOT(unlink()));
    row->addStretch(1);
  }

  layout->addStretch(1);
}

void BookLinkDialog::addButton(const QString &text, const char *slot) {
  N3ButtonLabel *button = construct_N3ButtonLabel(this);
  button->setProperty("borderedButton", true);
  button->setText(text);
  buttons->addWidget(button);
  QObject::connect(button, SIGNAL(tapped(bool)), this, slot);
}

void BookLinkDialog::changeEdition() {
  nh_log("BookLinkDialog::changeEdition()");
  EditionsDialog *editions = EditionsDialog::show(link.value("book_id").toString());
  QString id = contentId;
  QObject::connect(editions, &EditionsDialog::selected, [id](const QString &editionId) {
    Settings::getInstance()->setLinkedId(id, editionId, false);
  });
  changed();
  closeDialog();
}

void BookLinkDialog::unlink() {
  nh_log("BookLinkDialog::unlink()");
  Settings::getInstance()->setLinkedId(contentId, QString(), readwise);
  changed();
  closeDialog();
}

void BookLinkDialog::linkAnother() {
  nh_log("BookLinkDialog::linkAnother()");
  SearchDialog::show(contentId, readwise);
  changed();
  closeDialog();
}
