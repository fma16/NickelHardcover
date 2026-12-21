#pragma once

#include <QVariantMap>

#include "../widgets/dialog.h"

// Shows the book and edition a service last resolved for a Kobo book, from the
// details saved at each sync, so it works offline.
class BookLinkDialog : public Dialog {
  Q_OBJECT

public:
  static BookLinkDialog *show(const QString &contentId, bool readwise) {
    return new BookLinkDialog(contentId, readwise);
  }

  // One line for Settings, such as "Frankenstein • Ebook 2018".
  static QString summary(const QString &contentId, bool readwise);

Q_SIGNALS:
  // The link was changed or a dialog that changes it was opened.
  void changed();

private:
  BookLinkDialog(const QString &contentId, bool readwise);

  static bool isStale(const QString &contentId, bool readwise, const QVariantMap &link);

  void addButton(const QString &text, const char *slot);

private Q_SLOTS:
  void changeEdition();
  void unlink();
  void linkAnother();

private:

  QString contentId;
  bool readwise;
  QVariantMap link;
  QLayout *buttons = nullptr;
};
