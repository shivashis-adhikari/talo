use crate::db::{all, new_id, now, one, run};
use crate::error::{Fail, Result};
use crate::record;
use crate::store::{Library, Who};
use serde_json::{Value, json};

fn check(body: &str) -> Result<&str> {
    let b = body.trim();
    if b.is_empty() || b.chars().count() > 5000 { Err(Fail::invalid("Write a comment of up to 5,000 characters.")) } else { Ok(b) }
}

impl Library {
    /// `target` is a paragraph, a cell such as `Budget!B5`, or a shape. It is empty for a comment on
    /// the whole file.
    pub fn comments(&self, file: &str) -> Result<Vec<Value>> {
        all(&self.db(), "SELECT * FROM comments WHERE file = ?1 ORDER BY at", [file], |r| {
            Ok(json!({
                "id": r.get::<_, String>("id")?, "parent": r.get::<_, Option<String>>("parent")?, "target": r.get::<_, String>("target")?, "quote": r.get::<_, String>("quote")?,
                "name": r.get::<_, String>("name")?, "via": r.get::<_, Option<String>>("via")?, "body": r.get::<_, String>("body")?,
                "at": r.get::<_, i64>("at")?, "edited": r.get::<_, Option<i64>>("edited")?, "resolved": r.get::<_, Option<i64>>("resolved")?
            }))
        })
    }

    pub fn comment(&self, who: &Who, file: &str, parent: Option<&str>, target: &str, quote: &str, body: &str) -> Result<String> {
        let body = check(body)?;
        let mut db = self.db();
        let tx = db.transaction()?;
        crate::files::find(&tx, file)?;
        let target = match parent {
            // Replies belong to the first comment, so that a thread has one level.
            Some(p) => one(&tx, "SELECT target FROM comments WHERE id = ?1 AND file = ?2 AND parent IS NULL", (p, file), |r| {
                r.get::<_, String>(0)
            })?
            .ok_or_else(|| Fail::missing("That comment was deleted."))?,
            None => target.chars().take(300).collect(),
        };
        let id = new_id();
        run(
            &tx,
            "INSERT INTO comments (id, file, parent, target, quote, name, via, body, at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            (&id, file, parent, &target, quote.chars().take(200).collect::<String>(), &who.name, &who.via, body, now()),
        )?;
        record::add(&tx, &self.key, &who.actor(), "commented", Some(file), json!({"comment": id}))?;
        tx.commit()?;
        drop(db);
        self.tell("comments", file, json!({}));
        Ok(id)
    }

    fn comment_file(&self, id: &str) -> Result<String> {
        one(&self.db(), "SELECT file FROM comments WHERE id = ?1", [id], |r| r.get(0))?
            .ok_or_else(|| Fail::missing("That comment was deleted."))
    }

    pub fn update_comment(&self, id: &str, body: Option<&str>, resolved: Option<bool>) -> Result<()> {
        let file = self.comment_file(id)?;
        if let Some(b) = body {
            run(&self.db(), "UPDATE comments SET body = ?2, edited = ?3 WHERE id = ?1 AND via IS NULL", (id, check(b)?, now()))?;
        }
        if let Some(r) = resolved {
            run(&self.db(), "UPDATE comments SET resolved = ?2 WHERE id = ?1", (id, r.then(now)))?;
        }
        self.tell("comments", &file, json!({}));
        Ok(())
    }

    pub fn delete_comment(&self, id: &str) -> Result<()> {
        let file = self.comment_file(id)?;
        run(&self.db(), "DELETE FROM comments WHERE id = ?1", [id])?;
        self.tell("comments", &file, json!({}));
        Ok(())
    }
}
