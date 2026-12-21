//! Readwise Books v1. Session POSTs are deliberately never retried after an
//! ambiguous response: the API has no idempotency key or duplicate detection.
//! Kobo highlights go to the classic Readwise API (v2), which deduplicates them.
use std::{
  fs,
  path::{Path, PathBuf},
  time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use jiff::Timestamp;
use rusqlite::{Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use ureq::Agent;

use crate::{
  appcontext::AppContext,
  config::Config,
  database::{get_bookmarks, get_title_author},
  messages::{BookLink, Messages, SearchPages, SearchResult, User, UserBook},
  utils::{ExpectedError, normalize_identifiers, send_msg},
};

const BASE: &str = "https://readwise.io/books/api/v1";
// Same host and token as Books: https://readwise.io/api_deets
const HIGHLIGHTS: &str = "/api/v2/highlights/";
const LINK_HELP: &str = "To change the Readwise link, choose Unlink book (Readwise), then Manually link book (Readwise), without \"(Readwise)\" in Readwise-only mode, then close and reopen the book. Queued sessions keep their links; see README before changing them.";

#[cfg(test)]
mod tests;

pub struct Client {
  agent: Agent,
  token: String,
  base: String,
  directory: PathBuf,
}

#[derive(Debug)]
struct ApiError {
  message: String,
  // Only an explicit rejection proves that a session was not created.
  rejected: bool,
  retryable: bool,
  authentication: bool,
}

impl std::fmt::Display for ApiError {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.write_str(&self.message)
  }
}
impl std::error::Error for ApiError {}

// The API has no separate error code for future timestamps. Recognize only
// the explicit time rejection, never all invalid_value errors or a 5xx reply.
fn clock_advice(method: &str, path: &str, error: &Value) -> &'static str {
  let future = |value: &Value| {
    value["message"]
      .as_str()
      .is_some_and(|s| s.to_ascii_lowercase().contains("times must not be in the future"))
  };
  if method == "POST"
    && path == "/sessions"
    && error["code"] == "invalid_value"
    && (future(error)
      || error["details"]
        .as_array()
        .is_some_and(|details| details.iter().any(future)))
  {
    "Readwise refused a session that ends in the future: the Kobo clock is ahead, or was while you read. Check the Kobo clock, then sync again in a few minutes. The session stays queued with its original times."
  } else {
    ""
  }
}

// What to do comes first; the request diagnostic follows for bug reports.
fn advised(advice: &str, diagnostic: String) -> String {
  if advice.is_empty() {
    diagnostic
  } else {
    format!("{advice} ({diagnostic})")
  }
}

// Dialogs name a queued file by its path below the plugin folder, as seen over USB.
fn queued(path: &Path) -> String {
  format!(
    "readwise-sessions/{}",
    path.file_name().unwrap_or_default().to_string_lossy()
  )
}

// A .sending or .failed file blocks the queue; say which case it is.
fn paused(path: &Path) -> String {
  let cause = if path.extension().is_some_and(|e| e == "sending") {
    "it is not known whether Readwise received session"
  } else {
    "Readwise rejected, or the plugin could not read, session"
  };
  format!(
    "Readwise uploads are paused: {cause} {}. Do not resend it; see Troubleshooting in the README.",
    queued(path)
  )
}

// Keep service-specific codes: the generic Unauthorized/BookNotFound codes
// trigger Hardcover OAuth or link actions in Nickel, including in dual mode.
// Nickel titles the dialog of a Readwise command "Readwise Books", so only a
// message covering both services names them, through `services`.
pub fn sync_error(error: &anyhow::Error, services: Option<&str>) -> anyhow::Error {
  let message = match services {
    Some(services) => format!("{services}: {error:#}"),
    None => format!("{error:#}"),
  };
  match error.downcast_ref::<ExpectedError>() {
    Some(ExpectedError::ReadwiseAuth(_)) => ExpectedError::ReadwiseAuth(message),
    Some(ExpectedError::BookNotFound(_) | ExpectedError::ReadwiseBookNotFound(_)) => {
      ExpectedError::ReadwiseBookNotFound(message)
    }
    _ if error
      .downcast_ref::<ApiError>()
      .is_some_and(|error| error.authentication) =>
    {
      ExpectedError::ReadwiseAuth(message)
    }
    _ => ExpectedError::ReadwiseSync(message),
  }
  .into()
}

fn escape(text: &str) -> String {
  text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// Summarizes a documented Readwise Error object: code, message and each
/// rejected field. Readwise states that its messages never repeat submitted
/// values, and requests never echo the token. The text is escaped because
/// Nickel renders dialogs as HTML, and bounded to keep dialogs readable.
fn describe(error: &Value) -> String {
  use std::fmt::Write;
  let text = |value: &Value| value.as_str().unwrap_or("").trim().to_owned();
  let message = text(&error["message"]);
  let mut summary = error["code"].as_str().unwrap_or("unknown").to_owned();
  if !message.is_empty() {
    let _ = write!(summary, ": {message}");
  }
  for detail in error["details"].as_array().into_iter().flatten() {
    let field = format!("{} {}", text(&detail["location"]), text(&detail["field"]));
    let _ = write!(summary, " [{}: {}", field.trim(), text(&detail["code"]));
    let reason = text(&detail["message"]);
    if !reason.is_empty() && !message.contains(&reason) {
      let _ = write!(summary, " — {reason}");
    }
    summary.push(']');
  }
  escape(&summary.chars().take(400).collect::<String>())
}

#[derive(Deserialize, Serialize)]
struct Session {
  content_id: String,
  title: String,
  author: String,
  // Absent from sessions queued before this field existed or when Nickel does not export the name.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  device_model: Option<String>,
  linked_id: Option<i64>,
  book_id: Option<i64>,
  started_at: Timestamp,
  ended_at: Timestamp,
  percent_at_start: f64,
  percent_at_end: f64,
  publish_to_feed: bool,
}

impl Session {
  fn read_pending(path: &Path) -> Result<Self> {
    let bytes = fs::read(path).with_context(|| escape(&format!("Cannot read Readwise session {}", path.display())))?;
    let parsed = serde_json::from_slice::<Self>(&bytes)
      .map_err(|error| format!("the file is incomplete or damaged ({error})"))
      .and_then(|session| {
        let progress = 0.0..=1.0;
        if session.ended_at <= session.started_at {
          Err("it does not end after it starts".to_owned())
        } else if !progress.contains(&session.percent_at_start) || !progress.contains(&session.percent_at_end) {
          Err("its progress is outside 0 to 100%".to_owned())
        } else if session.percent_at_end <= session.percent_at_start {
          Err("it records no reading progress".to_owned())
        } else {
          Ok(session)
        }
      });
    let session = match parsed {
      Ok(session) => session,
      Err(reason) => {
        // Preserve original bytes and block newer progress. Only unsent .json
        // files enter here, never an acknowledged .sent or uncertain .sending.
        let failed = path.with_extension("failed");
        fs::rename(path, &failed)?;
        fs::File::open(path.parent().unwrap())?.sync_all()?;
        bail!(
          "{}",
          escape(&format!(
            "Queued Readwise session {} is invalid: {reason}. It was kept unchanged and Readwise uploads are paused. See Troubleshooting in the README.",
            queued(&failed)
          ))
        );
      }
    };
    // A clock correction may leave valid recorded times ahead of local now.
    // This is temporary, not corruption; keep the original .json unchanged.
    ensure!(
      session.ended_at <= Timestamp::now(),
      "A queued Readwise session ends in the future, at {}. Check the Kobo clock, then sync again after that time. The session stays queued.",
      session.ended_at.strftime("%Y-%m-%d %H:%M:%S UTC")
    );
    Ok(session)
  }
}

impl Client {
  fn new(context: &AppContext) -> Result<Self> {
    ensure!(!context.config.readwise_token.trim().is_empty(), ExpectedError::ReadwiseAuth(
      "Set readwise_token in .adds/NickelHardcover/config.ini using https://readwise.io/access_token, then reopen the book.".into()));
    Ok(Self {
      agent: Agent::config_builder()
        .http_status_as_error(false)
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(30)))
        .user_agent("Bookwise-Nickel/0.1")
        .build()
        .into(),
      token: context.config.readwise_token.trim().into(),
      base: BASE.into(),
      directory: Config::get_dir()?,
    })
  }

  fn request(&self, method: &str, path: &str, body: Option<Value>) -> Result<Value, ApiError> {
    let retry_path = self.directory.join(if path.starts_with("/api/v2/") {
      "readwise-highlights-retry-at"
    } else {
      "readwise-books-retry-at"
    });
    // An old shared deadline could belong to either API. Honor it until expiry
    // after an upgrade, but only write the separate deadlines from now on.
    for path in [self.directory.join("readwise-retry-at"), retry_path.clone()] {
      if let Ok(value) = fs::read_to_string(path)
        && let Ok(until) = value.parse::<i64>()
        && until > Timestamp::now().as_second()
      {
        return Err(ApiError {
          message: "Readwise rate limit: wait before syncing again.".into(),
          rejected: true,
          retryable: true,
          authentication: false,
        });
      }
    }
    let url = if path.starts_with("/api/v2/") {
      format!("{}{path}", self.base.trim_end_matches("/books/api/v1"))
    } else {
      format!("{}{path}", self.base)
    };
    let auth = format!("Token {}", self.token);
    let response = match method {
      "GET" => self.agent.get(&url).header("Authorization", &auth).call(),
      "POST" => self
        .agent
        .post(&url)
        .header("Authorization", &auth)
        .send_json(body.unwrap()),
      "PATCH" => self
        .agent
        .patch(&url)
        .header("Authorization", &auth)
        .send_json(body.unwrap()),
      _ => unreachable!(),
    };
    // Never include request/header debug output, which could contain the token.
    let mut response = response.map_err(|_| ApiError {
      message: "Readwise network failure. A session whose delivery is uncertain will not be sent again automatically."
        .into(),
      rejected: false,
      retryable: false,
      authentication: false,
    })?;
    let status = response.status().as_u16();
    if status == 429 {
      let seconds = response
        .headers()
        .get("retry-after")
        .and_then(|h| h.to_str().ok())
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(60)
        .max(1);
      let until = Timestamp::now().as_second().saturating_add(seconds);
      fs::write(retry_path, until.to_string()).map_err(|_| ApiError {
        message: "Cannot save Readwise rate-limit deadline.".into(),
        rejected: true,
        retryable: false,
        authentication: false,
      })?;
    }
    if status != 200 {
      // Name the request and keep the documented error detail for diagnosis.
      let error = response
        .body_mut()
        .read_json::<Value>()
        .map_or(Value::Null, |body| body["error"].clone());
      let detail = if error.is_object() {
        format!(" Detail: {}", describe(&error))
      } else {
        String::new()
      };
      let advice = if status == 400 {
        clock_advice(method, path, &error)
      } else {
        ""
      };
      let summary = match status {
        401 => "Readwise token is invalid. Update readwise_token in config.ini.".into(),
        403 => "Readwise access denied. Check that your account has Readwise Books.".into(),
        429 => "Readwise rate limit reached. Retry after the server's waiting period.".into(),
        _ => format!("Readwise returned HTTP {status}."),
      };
      let path = path.split('?').next().unwrap_or(path);
      return Err(ApiError {
        message: advised(advice, format!("{summary} Request: {method} {path}.{detail}")),
        rejected: (400..500).contains(&status),
        retryable: matches!(status, 401 | 403 | 429) || !advice.is_empty(),
        authentication: matches!(status, 401 | 403),
      });
    }
    response.body_mut().read_json().map_err(|_| ApiError {
      message: "Invalid Readwise response; session delivery may be uncertain.".into(),
      rejected: false,
      retryable: false,
      authentication: false,
    })
  }

  fn batch(&self, method: &str, path: &str, item: Value) -> Result<Value, ApiError> {
    let response = self.request(
      method,
      path,
      Some(Value::Object(
        [("items".into(), Value::Array(vec![item]))].into_iter().collect(),
      )),
    )?;
    let results = response["results"]
      .as_array()
      .filter(|r| r.len() == 1)
      .ok_or_else(|| ApiError {
        message: "Invalid Readwise batch response; session delivery may be uncertain.".into(),
        rejected: false,
        retryable: false,
        authentication: false,
      })?;
    let result = &results[0];
    if result["status"] == "error" {
      let code = result["error"]["code"].as_str().unwrap_or("unknown");
      let advice = clock_advice(method, path, &result["error"]);
      return Err(ApiError {
        message: advised(
          advice,
          format!("Readwise rejected {method} {path}: {}", describe(&result["error"])),
        ),
        rejected: true,
        retryable: matches!(
          code,
          "rate_limited" | "unauthenticated" | "forbidden" | "insufficient_scope"
        ) || !advice.is_empty(),
        authentication: matches!(code, "unauthenticated" | "forbidden" | "insufficient_scope"),
      });
    }
    let valid = if method == "PATCH" {
      result["status"] == "updated"
    } else {
      result["status"] == "created" || result["status"] == "existing"
    };
    if !valid {
      return Err(ApiError {
        message: "Unknown Readwise batch outcome.".into(),
        rejected: false,
        retryable: false,
        authentication: false,
      });
    }
    Ok(result.clone())
  }

  fn book(&self, id: i64) -> Result<Value> {
    ensure!(id > 0, "Invalid Readwise library book ID");
    let value = self.request("GET", &format!("/books?ids={id}"), None)?;
    let book = value["results"]
      .as_array()
      .and_then(|books| books.iter().find(|b| b["id"] == id))
      .cloned()
      .ok_or_else(|| {
        ExpectedError::ReadwiseBookNotFound(format!("Readwise library book {id} not found. {LINK_HELP}"))
      })?;
    ensure!(
      book["status"] != "deleted",
      ExpectedError::ReadwiseBookNotFound(format!(
        "Readwise library book {id} is deleted in Readwise, and syncing will not restore it. Restore it in Readwise Books, then sync again; its sessions stay queued until then. See Troubleshooting in the README."
      ))
    );
    Ok(book)
  }

  fn ensure_book(
    &self,
    context: &mut AppContext,
    content_id: &str,
    linked_id: Option<i64>,
    title: &str,
    author: &str,
  ) -> Result<i64> {
    // Cache even unmatched books: POST /books only deduplicates catalog matches.
    let mut db = Connection::open(self.directory.join("readwise.sqlite"))?;
    db.busy_timeout(Duration::from_secs(35))?;
    db.execute_batch("CREATE TABLE IF NOT EXISTS books (content_id TEXT PRIMARY KEY, book_id INTEGER NOT NULL)")?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if let Some(id) = linked_id {
      send_link(content_id, &self.book(id)?)?;
      if !content_id.is_empty() {
        tx.execute(
          "INSERT OR REPLACE INTO books VALUES (?1, ?2)",
          rusqlite::params![content_id, id],
        )?;
      }
      tx.commit()?;
      return Ok(id);
    }
    if let Some(id) = tx
      .query_row("SELECT book_id FROM books WHERE content_id=?1", [content_id], |r| {
        r.get(0)
      })
      .optional()?
    {
      ensure!(id > 0, ExpectedError::BookNotFound("A previous book creation had an uncertain outcome. Find the book in Readwise and link it manually before retrying.".into()));
      send_link(content_id, &self.book(id)?)?;
      return Ok(id);
    }
    let product = match normalize_identifiers(context, None, Some(content_id)) {
      Ok((_, identifiers)) if !identifiers.is_empty() => {
        let id = identifiers.iter().find(|s| s.len() == 13).unwrap_or(&identifiers[0]);
        if id.chars().all(|c| c.is_ascii_digit()) || id.ends_with('X') {
          json!({"isbn": id})
        } else {
          json!({"asin": id})
        }
      }
      _ => {
        ensure!(
          !title.trim().is_empty() && !author.trim().is_empty(),
          ExpectedError::BookNotFound(
            "No ISBN or title/author available. Add the book to Readwise Books, then use Manually link book.".into()
          )
        );
        json!({"title": title, "author": author})
      }
    };
    tx.execute("INSERT INTO books VALUES (?1, -1)", [content_id])?;
    tx.commit()?;
    let result = match self.batch(
      "POST",
      "/books",
      json!({"product": product, "status": "currently_reading"}),
    ) {
      Ok(result) => result,
      Err(error) => {
        if error.rejected {
          db.execute("DELETE FROM books WHERE content_id=?1", [content_id])?;
        }
        return Err(error.into());
      }
    };
    let id = result["book_id"]
      .as_i64()
      .filter(|id| *id > 0)
      .context("Readwise returned no book_id")?;
    db.execute(
      "UPDATE books SET book_id=?2 WHERE content_id=?1",
      rusqlite::params![content_id, id],
    )?;
    Ok(id)
  }

  fn flush(&self, context: &mut AppContext) -> Result<()> {
    let lock = fs::File::options()
      .write(true)
      .create(true)
      .truncate(false)
      .open(self.directory.join("readwise-sync.lock"))?;
    lock.try_lock().context("Another Readwise sync is already running")?;
    let spool = self.directory.join("readwise-sessions");
    fs::create_dir_all(&spool)?;
    let mut paths = fs::read_dir(&spool)?
      .map(|entry| entry.map(|e| e.path()))
      .collect::<std::io::Result<Vec<_>>>()?;
    paths.sort(); // UTC timestamp prefixes keep older progress before newer progress.
    // Stop rather than sending newer progress over an unresolved older session.
    if let Some(path) = paths
      .iter()
      .find(|p| matches!(p.extension().and_then(|s| s.to_str()), Some("sending" | "failed")))
    {
      bail!("{}", escape(&paused(path)));
    }
    for path in paths.iter().filter(|p| p.extension().is_some_and(|e| e == "json")) {
      let mut session = Session::read_pending(path)?;
      let id = self.ensure_book(
        context,
        &session.content_id,
        session.linked_id,
        &session.title,
        &session.author,
      )?;
      let sending = path.with_extension("sending");
      // Atomic claim prevents two sync processes from POSTing this same file.
      fs::rename(path, &sending).context("Cannot claim queued session; another sync may be running")?;
      session.book_id = Some(id);
      fs::write(&sending, serde_json::to_vec(&session)?)?;
      fs::File::open(&sending)?.sync_all()?;
      fs::File::open(&spool)?.sync_all()?;
      let mut device = json!({"type": "E-Reader", "vendor": "Kobo"});
      // The feed shows only the model, so keep Nickel's full name such as "Kobo Libra Colour".
      // Readwise rejects a model outside 1 to 100 characters.
      if let Some(model) = session.device_model.as_deref().map(str::trim)
        && (1..=100).contains(&model.chars().count())
      {
        device["model"] = model.into();
      }
      let outcome = self.batch(
        "POST",
        "/sessions",
        json!({
          "book_id": id, "started_at": session.started_at, "ended_at": session.ended_at,
          "format": "ebook", "percent_at_start": session.percent_at_start,
          "percent_at_end": session.percent_at_end, "publish_to_feed": session.publish_to_feed,
          "device": device
        }),
      );
      match outcome {
        Ok(result) if result["session_id"].as_i64().is_some_and(|id| id > 0) => {
          // Persist the acknowledgement before any subsequent book PATCH.
          fs::rename(&sending, path.with_extension("sent"))?;
          fs::File::open(&spool)?.sync_all()?;
        }
        Ok(_) => bail!("Readwise returned no session_id. Delivery is uncertain; see Troubleshooting in the README."),
        Err(error) => {
          if error.rejected {
            fs::rename(
              &sending,
              if error.retryable {
                path.clone()
              } else {
                path.with_extension("failed")
              },
            )?;
          }
          return Err(error.into());
        }
      }
    }
    // A failed shelf update must not cause an already accepted session to replay.
    let mut sent = fs::read_dir(&spool)?
      .map(|e| e.map(|e| e.path()))
      .collect::<std::io::Result<Vec<_>>>()?;
    sent.sort();
    for path in sent.iter().filter(|p| p.extension().is_some_and(|e| e == "sent")) {
      let session: Session = serde_json::from_slice(&fs::read(path)?)?;
      let id = session
        .book_id
        .context("Acknowledged session has no Readwise book ID")?;
      // A book can be deleted after the session was accepted, including while
      // the device is offline. Do not resurrect it during a shelf-update retry.
      // This read also describes a book created during this sync.
      send_link(&session.content_id, &self.book(id)?)?;
      // 1.0 is the exact API boundary; rounding near-complete books up is wrong.
      #[allow(clippy::float_cmp)]
      let finished = session.percent_at_end == 1.0;
      let mut change = json!({"id": id, "status": if finished { "finished" } else { "currently_reading" }});
      if finished {
        change["finished_reading_at"] = json!(session.ended_at);
      }
      self.batch("PATCH", "/books", change)?;
      fs::remove_file(path)?;
    }
    Ok(())
  }

  /// Sends every visible Kobo highlight of the book on each sync. Readwise
  /// deduplicates by title, author, text and source URL, so a resend or a retry
  /// after an uncertain outcome creates nothing new.
  fn send_highlights(&self, context: &mut AppContext, content_id: &str) -> Result<()> {
    let mut bookmarks = get_bookmarks(context, content_id)?;
    bookmarks.retain(|b| !b.text.trim().is_empty());
    if bookmarks.is_empty() {
      return Ok(());
    }
    bookmarks.sort_by_key(|b| b.date_created);
    let (title, author) = get_title_author(context, content_id)?;
    // Without a title Readwise files highlights under a generic "Quotes" book.
    ensure!(
      !title.trim().is_empty(),
      "Kobo has no title for this book; its highlights were not sent."
    );
    // Documented maximum lengths; a longer field would reject the whole request.
    let limit = |text: &str, max: usize| text.trim().chars().take(max).collect::<String>();
    let highlights: Vec<Value> = bookmarks
      .iter()
      .map(|bookmark| {
        let mut item = json!({
          "text": limit(&bookmark.text, 8191), "title": limit(&title, 511), "author": limit(&author, 1024),
          "category": "books", "source_type": "bookwise_nickel", "highlighted_at": bookmark.date_created,
        });
        if let Some(note) = bookmark.annotation.as_deref().map(|n| limit(n, 8191))
          && !note.is_empty()
        {
          item["note"] = note.into();
        }
        // Position in millionths of the book orders highlights stably as new ones arrive.
        if let Some(location) = bookmark.location {
          item["location"] = json!((location * 1_000_000.0).round() as i64);
          item["location_type"] = "order".into();
        }
        item
      })
      .collect();
    log::info!("Send {} Kobo highlights to Readwise", highlights.len());
    let mut book_id = None;
    for chunk in highlights.chunks(100) {
      let response = self
        .request("POST", HIGHLIGHTS, Some(json!({ "highlights": chunk })))
        .context("Kobo highlights: the next sync sends them again")?;
      let books = response.as_array().context("Invalid Readwise highlights response")?;
      book_id = book_id.or_else(|| books.iter().find_map(|b| b["id"].as_i64()).filter(|id| *id > 0));
    }
    self
      .update_notes(content_id, book_id, &highlights)
      .context("Kobo highlight notes: the next sync retries")
  }

  /// Deduplication ignores notes, so edited notes are patched like Hardcover's
  /// journal: match by text and creation second. Readwise may omit the book from
  /// the POST reply when nothing was created, hence the cached ID.
  fn update_notes(&self, content_id: &str, book_id: Option<i64>, highlights: &[Value]) -> Result<()> {
    let db = Connection::open(self.directory.join("readwise.sqlite"))?;
    db.busy_timeout(Duration::from_secs(35))?;
    db.execute_batch(
      "CREATE TABLE IF NOT EXISTS highlight_books (content_id TEXT PRIMARY KEY, book_id INTEGER NOT NULL)",
    )?;
    let book_id = if let Some(id) = book_id {
      db.execute(
        "INSERT OR REPLACE INTO highlight_books VALUES (?1, ?2)",
        rusqlite::params![content_id, id],
      )?;
      id
    } else if let Some(id) = db
      .query_row(
        "SELECT book_id FROM highlight_books WHERE content_id=?1",
        [content_id],
        |r| r.get(0),
      )
      .optional()?
    {
      id
    } else {
      log::info!("Readwise returned no highlights book; notes are checked at a later sync");
      return Ok(());
    };
    let mut existing = Vec::new();
    for page in 1.. {
      let value = self.request(
        "GET",
        &format!("{HIGHLIGHTS}?book_id={book_id}&page_size=1000&page={page}"),
        None,
      )?;
      existing.extend(
        value["results"]
          .as_array()
          .context("Invalid Readwise highlights list")?
          .iter()
          .cloned(),
      );
      if value["next"].is_null() {
        break;
      }
    }
    let second = |at: &Value| {
      at.as_str()
        .and_then(|s| s.parse::<Timestamp>().ok())
        .map(Timestamp::as_second)
    };
    for item in highlights {
      let note = item["note"].as_str().unwrap_or("");
      let Some(id) = existing
        .iter()
        .find(|h| {
          h["text"].as_str().map(str::trim) == item["text"].as_str()
            && second(&h["highlighted_at"]).is_some_and(|at| Some(at) == second(&item["highlighted_at"]))
        })
        .filter(|h| h["note"].as_str().unwrap_or("").trim() != note)
        .and_then(|h| h["id"].as_i64())
      else {
        continue;
      };
      self.request("PATCH", &format!("{HIGHLIGHTS}{id}/"), Some(json!({ "note": note })))?;
    }
    Ok(())
  }
}

/// Reports the Readwise book and catalog edition a Kobo book resolved to.
fn send_link(content_id: &str, book: &Value) -> Result<()> {
  if content_id.is_empty() {
    return Ok(());
  }
  let text = |value: &Value| value.as_str().filter(|s| !s.trim().is_empty()).map(str::to_string);
  let product = &book["product"];
  send_msg!(&Messages::BookLink(BookLink {
    service: "readwise".into(),
    content_id: content_id.into(),
    book_id: book["id"].as_i64().unwrap_or_default(),
    edition_id: None,
    title: text(&book["title"]),
    author: text(&book["author"]),
    format: text(&product["format"]),
    publisher: None,
    release_date: text(&product["publishing_date"]),
    isbn: text(&product["isbn"]).or(text(&product["asin"])),
  }))
}

pub fn sync(context: &mut AppContext, content_id: &str, linked_id: Option<i64>) -> Result<()> {
  let client = Client::new(context)?;
  if linked_id.is_some() {
    client.ensure_book(context, content_id, linked_id, "", "")?;
  }
  let sessions = client.flush(context);
  // Highlights are idempotent, so a blocked session queue must not hold them back.
  // Queue drains without a book (content_id "") only flush sessions.
  if context.config.readwise_sync_annotations && !content_id.is_empty() {
    let highlights = client.send_highlights(context, content_id);
    return match (sessions, highlights) {
      (Err(sessions), Err(highlights)) => Err(sessions.context(format!("Kobo highlights also failed: {highlights:#}"))),
      (sessions, highlights) => sessions.and(highlights),
    };
  }
  sessions
}

pub fn get_user(context: &AppContext) -> Result<()> {
  Client::new(context)?.request("GET", "/books?limit=1", None)?;
  send_msg!(&Messages::User(User {
    id: 0,
    username: Some("Readwise Books".into()),
    account_privacy_setting_id: 0,
    account_privacy_setting: "private".into()
  }))
}

fn resolve(context: &mut AppContext, content_id: Option<&str>, linked_id: Option<i64>) -> Result<(Client, i64)> {
  let client = Client::new(context)?;
  let id = client.ensure_book(context, content_id.unwrap_or(""), linked_id, "", "")?;
  Ok((client, id))
}

pub fn get_book(context: &mut AppContext, content_id: Option<&str>, linked_id: Option<i64>) -> Result<()> {
  let (client, id) = resolve(context, content_id, linked_id)?;
  let book = client.book(id)?;
  send_msg!(&Messages::UserBook(UserBook {
    user_book_id: id,
    status_id: match book["status"].as_str() {
      Some("want_to_read") => 1,
      Some("currently_reading") => 2,
      Some("finished") => 3,
      Some("did_not_finish") => 5,
      _ => 0,
    },
    rating: book["rating"].as_f64(),
    review_raw: book["review"].as_str().map(str::to_string),
    reviewed_at: None,
    review_has_spoilers: false,
    sponsored_review: false,
  }))
}

pub fn set_book(
  context: &mut AppContext,
  content_id: Option<&str>,
  linked_id: Option<i64>,
  status: Option<i64>,
  rating: Option<f64>,
  text: Option<String>,
) -> Result<()> {
  let mut item = json!({});
  if let Some(status) = status {
    item["status"] = json!(match status {
      1 => "want_to_read",
      2 => "currently_reading",
      3 => "finished",
      5 => "did_not_finish",
      _ => bail!("Readwise Books has no Paused shelf"),
    });
  }
  if let Some(rating) = rating {
    ensure!(
      (0.25..=5.0).contains(&rating) && (rating * 4.0).fract() == 0.0,
      "Rating must be 0.25–5 in quarter-star steps"
    );
    item["rating"] = json!(rating);
  }
  if let Some(text) = text {
    item["review"] = if text.is_empty() { Value::Null } else { json!(text) };
  }
  let (client, id) = resolve(context, content_id, linked_id)?;
  item["id"] = json!(id);
  client.batch("PATCH", "/books", item)?;
  Ok(())
}

pub fn search(context: &AppContext, query: &str, limit: u64, page: i64) -> Result<()> {
  ensure!((1..=1000).contains(&limit) && page > 0, "Invalid search pagination");
  let page = u64::try_from(page)?;
  let client = Client::new(context)?;
  let mut path = "/books?limit=1000".to_string();
  let mut books = Vec::new();
  loop {
    let value = client.request("GET", &path, None)?;
    books.extend(
      value["results"]
        .as_array()
        .context("Missing books results")?
        .iter()
        .cloned(),
    );
    let Some(next) = value["next"].as_str() else { break };
    // Only follow pagination on this API, never forward credentials elsewhere.
    path = next
      .strip_prefix(&format!("{}/", client.base))
      .filter(|p| p.starts_with("books?"))
      .map(|p| format!("/{p}"))
      .context("Untrusted Readwise pagination URL")?;
  }
  let query = query.to_lowercase();
  let matching: Vec<_> = books
    .iter()
    .filter(|b| {
      b["status"] != "deleted"
        && format!(
          "{} {}",
          b["title"].as_str().unwrap_or(""),
          b["author"].as_str().unwrap_or("")
        )
        .to_lowercase()
        .contains(&query)
    })
    .collect();
  let total = (matching.len() as u64).div_ceil(limit);
  let results = matching
    .into_iter()
    .skip((page as usize - 1).saturating_mul(limit as usize))
    .take(limit as usize)
    .map(|b| SearchResult {
      id: b["id"].as_i64().map(|id| id.to_string()),
      title: b["title"].as_str().map(str::to_string),
      authors: b["author"].as_str().map(str::to_string).into_iter().collect(),
      image: b["product"]["cover_url"].as_str().map(str::to_string),
      rating: None,
      release_year: None,
      series: None,
      users_count: None,
    })
    .collect();
  send_msg!(&Messages::SearchPages(SearchPages { results, page, total }))
}
