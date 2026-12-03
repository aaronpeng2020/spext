//! Stand-in for spext-core: pinyin keys + a SQLite lexicon, exposed through UniFFI.
use pinyin::ToPinyin;
use std::sync::Mutex;

uniffi::setup_scaffolding!();

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum CoreError {
    #[error("db: {0}")]
    Db(String),
}
impl From<rusqlite::Error> for CoreError {
    fn from(e: rusqlite::Error) -> Self { CoreError::Db(e.to_string()) }
}

/// Toneless pinyin key: "会话" -> "hui hua"; non-Chinese chars kept lowercase.
#[uniffi::export]
pub fn pinyin_key(text: String) -> String {
    let mut out: Vec<String> = Vec::new();
    for (ch, py) in text.chars().zip(text.as_str().to_pinyin()) {
        match py {
            Some(p) => out.push(p.plain().to_string()),
            None if !ch.is_whitespace() => out.push(ch.to_lowercase().to_string()),
            None => {}
        }
    }
    out.join(" ")
}

#[derive(uniffi::Object)]
pub struct Lexicon { conn: Mutex<rusqlite::Connection> }

#[uniffi::export]
impl Lexicon {
    #[uniffi::constructor]
    pub fn open(path: String) -> Result<std::sync::Arc<Self>, CoreError> {
        let conn = rusqlite::Connection::open(path)?;
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE IF NOT EXISTS lexicon(word TEXT PRIMARY KEY, key TEXT NOT NULL, uses INTEGER NOT NULL DEFAULT 0);
             CREATE INDEX IF NOT EXISTS lexicon_key ON lexicon(key);")?;
        Ok(std::sync::Arc::new(Self { conn: Mutex::new(conn) }))
    }

    pub fn add(&self, word: String) -> Result<(), CoreError> {
        let key = pinyin_key(word.clone());
        self.conn.lock().unwrap().execute(
            "INSERT INTO lexicon(word, key, uses) VALUES (?1, ?2, 1)
             ON CONFLICT(word) DO UPDATE SET uses = uses + 1", (&word, &key))?;
        Ok(())
    }

    /// Words sharing the pinyin key of `heard` but spelled differently (homophone candidates).
    pub fn homophones(&self, heard: String) -> Result<Vec<String>, CoreError> {
        let key = pinyin_key(heard.clone());
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare("SELECT word FROM lexicon WHERE key = ?1 AND word != ?2 ORDER BY uses DESC")?;
        let rows = stmt.query_map((&key, &heard), |r| r.get::<_, String>(0))?;
        Ok(rows.filter_map(Result::ok).collect())
    }
}
