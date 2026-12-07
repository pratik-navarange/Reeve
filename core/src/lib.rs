#![allow(dead_code)]
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};


#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    #[error("db: {0}")]
    Db(String),
    #[error("invalid: {0}")]
    Invalid(String),
}
impl From<rusqlite::Error> for CoreError {
    fn from(e: rusqlite::Error) -> Self { CoreError::Db(e.to_string()) }
}
impl From<serde_json::Error> for CoreError {
    fn from(e: serde_json::Error) -> Self { CoreError::Invalid(e.to_string()) }
}
type R<T> = Result<T, CoreError>;

pub struct PersonBalance { pub id: i64, pub name: String, pub pending: i64, pub to_pay: i64, pub returned: i64 }
pub struct PersonTxn { pub id: i64, pub person_id: i64, pub kind: i32, pub amount: i64, pub returnable: bool, pub date: i64, pub note: String }
pub struct PeopleSummary { pub to_receive: i64, pub to_pay: i64, pub settled: i64 }
pub struct CategoryTotal { pub category: String, pub total: i64 }
pub struct ExpenseItem { pub id: i64, pub amount: i64, pub category: String, pub date: i64, pub note: String }
pub struct MonthlySummary { pub limit: i64, pub spent: i64, pub categories: Vec<CategoryTotal> }

pub struct PlanItem { pub id: i64, pub title: String, pub amount: i64, pub done: bool, pub date: i64 }

// kind: 0 = GIVEN (lent), 1 = RETURNED (they paid me), 2 = BORROWED, 3 = REPAID (I paid them). Amounts in paise. Dates = unix seconds UTC.
const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS people(id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE COLLATE NOCASE);
CREATE TABLE IF NOT EXISTS txns(id INTEGER PRIMARY KEY, person_id INTEGER NOT NULL REFERENCES people(id),
  kind INTEGER NOT NULL, amount INTEGER NOT NULL CHECK(amount>0), returnable INTEGER NOT NULL DEFAULT 1,
  date INTEGER NOT NULL, note TEXT NOT NULL DEFAULT '');
CREATE INDEX IF NOT EXISTS idx_txn_person ON txns(person_id, date);
CREATE TABLE IF NOT EXISTS expenses(id INTEGER PRIMARY KEY, amount INTEGER NOT NULL CHECK(amount>0),
  category TEXT NOT NULL, date INTEGER NOT NULL, note TEXT NOT NULL DEFAULT '');
CREATE INDEX IF NOT EXISTS idx_exp_date ON expenses(date);
CREATE TABLE IF NOT EXISTS plans(id INTEGER PRIMARY KEY, title TEXT NOT NULL, amount INTEGER NOT NULL DEFAULT 0, done INTEGER NOT NULL DEFAULT 0, date INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS settings(key TEXT PRIMARY KEY, value TEXT NOT NULL);
";
const CATS: [&str; 6] = ["Food", "Travel", "Bills", "Shopping", "Savings", "Other"];

fn rows<T>(c: &Connection, sql: &str, f: impl Fn(&rusqlite::Row) -> rusqlite::Result<T>) -> Result<Vec<T>, CoreError> {
    let mut s = c.prepare(sql)?;
    let v = s.query_map([], |r| f(r))?.collect::<Result<Vec<_>, _>>()?;
    Ok(v)
}
fn find_or_create(c: &Connection, name: &str) -> Result<i64, CoreError> {
    let name = name.trim();
    if name.is_empty() { return Err(CoreError::Invalid("name".into())); }
    let found: Option<i64> = c
        .query_row("SELECT id FROM people WHERE name=?1", [name], |r| r.get(0))
        .ok();
    if let Some(id) = found { return Ok(id); }
    c.execute("INSERT INTO people(name) VALUES(?1)", [name])?;
    Ok(c.last_insert_rowid())
}
fn pending_both(c: &Connection, pid: i64) -> Result<(i64, i64), CoreError> {
    let v: (i64, i64, i64, i64) = c.query_row(
        "SELECT COALESCE(SUM(CASE WHEN kind=0 AND returnable=1 THEN amount END),0),
                COALESCE(SUM(CASE WHEN kind=1 THEN amount END),0),
                COALESCE(SUM(CASE WHEN kind=2 THEN amount END),0),
                COALESCE(SUM(CASE WHEN kind=3 THEN amount END),0) FROM txns WHERE person_id=?1",
        [pid], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
    Ok(((v.0 - v.1).max(0), (v.2 - v.3).max(0)))
}
fn positive(a: i64) -> Result<(), CoreError> {
    if a > 0 { Ok(()) } else { Err(CoreError::Invalid("amount must be > 0".into())) }
}

fn kind_dir(k: i64) -> &'static str { match k { 0 => "G", 1 => "R", 2 => "B", _ => "P" } }
fn dir_kind(d: &str) -> i32 { match d { "G" => 0, "R" => 1, "B" => 2, _ => 3 } }

pub struct Db { conn: Mutex<Connection> }

impl Db {
    pub fn open(path: String) -> Result<Arc<Self>, CoreError> {
        let conn = Connection::open(path)?;
        let _ = conn.pragma_update(None, "journal_mode", "WAL");
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.execute_batch(SCHEMA)?;
        Ok(Arc::new(Self { conn: Mutex::new(conn) }))
    }

    // ---------- People ----------
    pub fn search_people(&self, q: String, limit: i64) -> Result<Vec<String>, CoreError> {
        let c = self.conn.lock().unwrap();
        let mut s = c.prepare("SELECT name FROM people WHERE name LIKE ?1 ORDER BY name LIMIT ?2")?;
        let v = s.query_map(params![format!("{}%", q.trim()), limit], |r| r.get(0))?
            .collect::<Result<Vec<String>, _>>()?;
        Ok(v)
    }
    pub fn list_people(&self) -> Result<Vec<PersonBalance>, CoreError> {
        let c = self.conn.lock().unwrap();
        rows(&c,
            "SELECT p.id, p.name,
               COALESCE(SUM(CASE WHEN t.kind=0 AND t.returnable=1 THEN t.amount END),0),
               COALESCE(SUM(CASE WHEN t.kind=1 THEN t.amount END),0),
               COALESCE(SUM(CASE WHEN t.kind=2 THEN t.amount END),0),
               COALESCE(SUM(CASE WHEN t.kind=3 THEN t.amount END),0)
             FROM people p LEFT JOIN txns t ON t.person_id=p.id GROUP BY p.id ORDER BY p.name",
            |r| {
                let (g, ret, b, pd): (i64, i64, i64, i64) = (r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?);
                Ok(PersonBalance { id: r.get(0)?, name: r.get(1)?, pending: (g - ret).max(0), to_pay: (b - pd).max(0), returned: ret })
            })
    }
    pub fn people_summary(&self) -> Result<PeopleSummary, CoreError> {
        let list = self.list_people()?;
        Ok(PeopleSummary {
            to_receive: list.iter().map(|p| p.pending).sum(),
            to_pay: list.iter().map(|p| p.to_pay).sum(),
            settled: list.iter().map(|p| p.returned).sum(),
        })
    }

    // ---------- Lending ----------
    pub fn add_given(&self, name: String, amount: i64, returnable: bool, date: i64, note: String) -> Result<i64, CoreError> {
        positive(amount)?;
        let mut c = self.conn.lock().unwrap();
        let tx = c.transaction()?;
        let pid = find_or_create(&tx, &name)?;
        tx.execute("INSERT INTO txns(person_id,kind,amount,returnable,date,note) VALUES(?1,0,?2,?3,?4,?5)",
            params![pid, amount, returnable as i32, date, note])?;
        tx.commit()?;
        Ok(pid)
    }
    pub fn add_return(&self, person_id: i64, amount: i64, date: i64, note: String) -> Result<(), CoreError> {
        positive(amount)?;
        self.conn.lock().unwrap().execute(
            "INSERT INTO txns(person_id,kind,amount,returnable,date,note) VALUES(?1,1,?2,1,?3,?4)",
            params![person_id, amount, date, note])?;
        Ok(())
    }
    /// Dono taraf clear: jo milna hai (RETURNED) aur jo dena hai (REPAID). Pending 0 ho to kuch nahi (double-tap safe).
    pub fn settle_person(&self, person_id: i64, date: i64) -> Result<i64, CoreError> {
        let mut c = self.conn.lock().unwrap();
        let tx = c.transaction()?;
        let (rec, pay) = pending_both(&tx, person_id)?;
        if rec > 0 {
            tx.execute("INSERT INTO txns(person_id,kind,amount,returnable,date,note) VALUES(?1,1,?2,1,?3,'Settled')",
                params![person_id, rec, date])?;
        }
        if pay > 0 {
            tx.execute("INSERT INTO txns(person_id,kind,amount,returnable,date,note) VALUES(?1,3,?2,1,?3,'Settled')",
                params![person_id, pay, date])?;
        }
        tx.commit()?;
        Ok(rec + pay)
    }
    /// Maine kisi se paise liye (mujhe dene hain).
    pub fn add_borrowed(&self, name: String, amount: i64, date: i64, note: String) -> Result<i64, CoreError> {
        positive(amount)?;
        let mut c = self.conn.lock().unwrap();
        let tx = c.transaction()?;
        let pid = find_or_create(&tx, &name)?;
        tx.execute("INSERT INTO txns(person_id,kind,amount,returnable,date,note) VALUES(?1,2,?2,1,?3,?4)",
            params![pid, amount, date, note])?;
        tx.commit()?;
        Ok(pid)
    }
    /// Maine paise wapas diye.
    pub fn add_repayment(&self, person_id: i64, amount: i64, date: i64, note: String) -> Result<(), CoreError> {
        positive(amount)?;
        self.conn.lock().unwrap().execute(
            "INSERT INTO txns(person_id,kind,amount,returnable,date,note) VALUES(?1,3,?2,1,?3,?4)",
            params![person_id, amount, date, note])?;
        Ok(())
    }
    pub fn person_txns(&self, person_id: i64) -> Result<Vec<PersonTxn>, CoreError> {
        let c = self.conn.lock().unwrap();
        let mut s = c.prepare("SELECT id,person_id,kind,amount,returnable,date,note FROM txns
                               WHERE person_id=?1 ORDER BY date DESC, id DESC")?;
        let v = s.query_map([person_id], |r| Ok(PersonTxn {
            id: r.get(0)?, person_id: r.get(1)?, kind: r.get(2)?, amount: r.get(3)?,
            returnable: r.get::<_, i32>(4)? != 0, date: r.get(5)?, note: r.get(6)?,
        }))?.collect::<Result<Vec<_>, _>>()?;
        Ok(v)
    }
    pub fn update_txn(&self, id: i64, amount: i64, note: String) -> Result<(), CoreError> {
        positive(amount)?;
        self.conn.lock().unwrap().execute("UPDATE txns SET amount=?2, note=?3 WHERE id=?1", params![id, amount, note])?;
        Ok(())
    }
    pub fn delete_txn(&self, id: i64) -> Result<(), CoreError> {
        self.conn.lock().unwrap().execute("DELETE FROM txns WHERE id=?1", [id])?;
        Ok(())
    }
    /// Undo ke liye: delete hui entry wapas usi id se.
    pub fn restore_txn(&self, t: PersonTxn) -> Result<(), CoreError> {
        self.conn.lock().unwrap().execute(
            "INSERT OR REPLACE INTO txns(id,person_id,kind,amount,returnable,date,note) VALUES(?1,?2,?3,?4,?5,?6,?7)",
            params![t.id, t.person_id, t.kind, t.amount, t.returnable as i32, t.date, t.note])?;
        Ok(())
    }

    // ---------- Budget ----------
    pub fn add_expense(&self, amount: i64, category: String, date: i64, note: String) -> Result<(), CoreError> {
        positive(amount)?;
        if !CATS.contains(&category.as_str()) { return Err(CoreError::Invalid("category".into())); }
        self.conn.lock().unwrap().execute(
            "INSERT INTO expenses(amount,category,date,note) VALUES(?1,?2,?3,?4)", params![amount, category, date, note])?;
        Ok(())
    }
    pub fn update_expense(&self, id: i64, amount: i64, category: String, note: String) -> Result<(), CoreError> {
        positive(amount)?;
        self.conn.lock().unwrap().execute(
            "UPDATE expenses SET amount=?2, category=?3, note=?4 WHERE id=?1", params![id, amount, category, note])?;
        Ok(())
    }
    pub fn delete_expense(&self, id: i64) -> Result<(), CoreError> {
        self.conn.lock().unwrap().execute("DELETE FROM expenses WHERE id=?1", [id])?;
        Ok(())
    }
    pub fn restore_expense(&self, e: ExpenseItem) -> Result<(), CoreError> {
        self.conn.lock().unwrap().execute(
            "INSERT OR REPLACE INTO expenses(id,amount,category,date,note) VALUES(?1,?2,?3,?4,?5)",
            params![e.id, e.amount, e.category, e.date, e.note])?;
        Ok(())
    }
    /// [from, to) unix seconds; app mahine ki range bhejta hai.
    pub fn list_expenses(&self, from: i64, to: i64) -> Result<Vec<ExpenseItem>, CoreError> {
        let c = self.conn.lock().unwrap();
        let mut s = c.prepare("SELECT id,amount,category,date,note FROM expenses
                               WHERE date>=?1 AND date<?2 ORDER BY date DESC, id DESC")?;
        let v = s.query_map([from, to], |r| Ok(ExpenseItem {
            id: r.get(0)?, amount: r.get(1)?, category: r.get(2)?, date: r.get(3)?, note: r.get(4)?,
        }))?.collect::<Result<Vec<_>, _>>()?;
        Ok(v)
    }
    pub fn set_monthly_limit(&self, paise: i64) -> Result<(), CoreError> {
        self.set_setting("limit".into(), paise.to_string())
    }
    pub fn monthly_summary(&self, from: i64, to: i64) -> Result<MonthlySummary, CoreError> {
        let limit: i64 = self.get_setting("limit".into())?.and_then(|s| s.parse().ok()).unwrap_or(0);
        let c = self.conn.lock().unwrap();
        let mut s = c.prepare("SELECT category, SUM(amount) FROM expenses WHERE date>=?1 AND date<?2
                               GROUP BY category ORDER BY 2 DESC")?;
        let categories = s.query_map([from, to], |r| Ok(CategoryTotal { category: r.get(0)?, total: r.get(1)? }))?
            .collect::<Result<Vec<_>, _>>()?;
        let spent: i64 = categories.iter().map(|c| c.total).sum();
        Ok(MonthlySummary { limit, spent, categories })
    }

    // ---------- Plans: is mahine kya lena hai ----------
    pub fn add_plan(&self, title: String, amount: i64, date: i64) -> Result<(), CoreError> {
        if title.trim().is_empty() { return Err(CoreError::Invalid("title".into())); }
        self.conn.lock().unwrap().execute("INSERT INTO plans(title,amount,done,date) VALUES(?1,?2,0,?3)",
            params![title.trim(), amount.max(0), date])?;
        Ok(())
    }
    pub fn list_plans(&self, from: i64, to: i64) -> Result<Vec<PlanItem>, CoreError> {
        let c = self.conn.lock().unwrap();
        let mut s = c.prepare("SELECT id,title,amount,done,date FROM plans WHERE date>=?1 AND date<?2 ORDER BY done, id")?;
        let v = s.query_map([from, to], |r| Ok(PlanItem {
            id: r.get(0)?, title: r.get(1)?, amount: r.get(2)?, done: r.get::<_, i32>(3)? != 0, date: r.get(4)?,
        }))?.collect::<Result<Vec<_>, _>>()?;
        Ok(v)
    }
    pub fn set_plan_done(&self, id: i64, done: bool) -> Result<(), CoreError> {
        self.conn.lock().unwrap().execute("UPDATE plans SET done=?2 WHERE id=?1", params![id, done as i32])?;
        Ok(())
    }
    pub fn update_plan(&self, id: i64, title: String, amount: i64) -> Result<(), CoreError> {
        self.conn.lock().unwrap().execute("UPDATE plans SET title=?2, amount=?3 WHERE id=?1", params![id, title.trim(), amount.max(0)])?;
        Ok(())
    }
    pub fn delete_plan(&self, id: i64) -> Result<(), CoreError> {
        self.conn.lock().unwrap().execute("DELETE FROM plans WHERE id=?1", [id])?;
        Ok(())
    }
    pub fn restore_plan(&self, p: PlanItem) -> Result<(), CoreError> {
        self.conn.lock().unwrap().execute("INSERT OR REPLACE INTO plans(id,title,amount,done,date) VALUES(?1,?2,?3,?4,?5)",
            params![p.id, p.title, p.amount, p.done as i32, p.date])?;
        Ok(())
    }

    // ---------- Settings / Backup ----------
    pub fn set_setting(&self, key: String, value: String) -> Result<(), CoreError> {
        self.conn.lock().unwrap().execute(
            "INSERT INTO settings(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=?2", params![key, value])?;
        Ok(())
    }
    pub fn get_setting(&self, key: String) -> Result<Option<String>, CoreError> {
        let c = self.conn.lock().unwrap();
        let mut s = c.prepare("SELECT value FROM settings WHERE key=?1")?;
        let v = s.query_map([key], |r| r.get(0))?.collect::<Result<Vec<String>, _>>()?;
        Ok(v.into_iter().next())
    }
    pub fn export_json(&self) -> Result<String, CoreError> {
        let c = self.conn.lock().unwrap();
        let people = rows(&c, "SELECT id,name FROM people", |r| Ok(json!({"id":r.get::<_,i64>(0)?,"name":r.get::<_,String>(1)?})))?;
        let txns = rows(&c, "SELECT id,person_id,kind,amount,returnable,date,note FROM txns", |r| Ok(json!({
            "id":r.get::<_,i64>(0)?,"person_id":r.get::<_,i64>(1)?,"kind":r.get::<_,i64>(2)?,"amount":r.get::<_,i64>(3)?,
            "returnable":r.get::<_,i64>(4)?,"date":r.get::<_,i64>(5)?,"note":r.get::<_,String>(6)?})))?;
        let exps = rows(&c, "SELECT id,amount,category,date,note FROM expenses", |r| Ok(json!({
            "id":r.get::<_,i64>(0)?,"amount":r.get::<_,i64>(1)?,"category":r.get::<_,String>(2)?,
            "date":r.get::<_,i64>(3)?,"note":r.get::<_,String>(4)?})))?;
        let sets = rows(&c, "SELECT key,value FROM settings", |r| Ok(json!({"key":r.get::<_,String>(0)?,"value":r.get::<_,String>(1)?})))?;
        let plans = rows(&c, "SELECT id,title,amount,done,date FROM plans", |r| Ok(json!({"id":r.get::<_,i64>(0)?,"title":r.get::<_,String>(1)?,"amount":r.get::<_,i64>(2)?,"done":r.get::<_,i64>(3)?,"date":r.get::<_,i64>(4)?})))?;
        Ok(serde_json::to_string(&json!({"app":"reeve","version":1,"people":people,"txns":txns,"expenses":exps,"settings":sets,"plans":plans}))?)
    }
    pub fn import_json(&self, data: String) -> Result<(), CoreError> {
        let v: Value = serde_json::from_str(&data)?;
        if v["app"] != "reeve" { return Err(CoreError::Invalid("not a Reeve backup".into())); }
        let empty = vec![];
        let arr = |k: &str| v[k].as_array().unwrap_or(&empty).clone();
        let mut c = self.conn.lock().unwrap();
        let tx = c.transaction()?;
        tx.execute_batch("DELETE FROM txns; DELETE FROM people; DELETE FROM expenses; DELETE FROM settings; DELETE FROM plans;")?;
        for p in arr("people") {
            tx.execute("INSERT INTO people(id,name) VALUES(?1,?2)", params![p["id"].as_i64(), p["name"].as_str()])?;
        }
        for t in arr("txns") {
            tx.execute("INSERT INTO txns(id,person_id,kind,amount,returnable,date,note) VALUES(?1,?2,?3,?4,?5,?6,?7)",
                params![t["id"].as_i64(), t["person_id"].as_i64(), t["kind"].as_i64(), t["amount"].as_i64(),
                        t["returnable"].as_i64(), t["date"].as_i64(), t["note"].as_str().unwrap_or("")])?;
        }
        for e in arr("expenses") {
            tx.execute("INSERT INTO expenses(id,amount,category,date,note) VALUES(?1,?2,?3,?4,?5)",
                params![e["id"].as_i64(), e["amount"].as_i64(), e["category"].as_str(), e["date"].as_i64(), e["note"].as_str().unwrap_or("")])?;
        }
        for s in arr("settings") {
            tx.execute("INSERT INTO settings(key,value) VALUES(?1,?2)", params![s["key"].as_str(), s["value"].as_str()])?;
        }
        for p in arr("plans") {
            tx.execute("INSERT INTO plans(id,title,amount,done,date) VALUES(?1,?2,?3,?4,?5)",
                params![p["id"].as_i64(), p["title"].as_str(), p["amount"].as_i64(), p["done"].as_i64(), p["date"].as_i64()])?;
        }
        tx.commit()?;
        Ok(())
    }
}

// ---------- Engine: prototype ka poora logic yahan (state + operations) ----------
impl Db {
    fn one(&self, sql: &str, id: i64, f: impl Fn(&rusqlite::Row) -> rusqlite::Result<Value>) -> Result<Option<Value>, CoreError> {
        let c = self.conn.lock().unwrap();
        let mut s = c.prepare(sql)?;
        let v = s.query_map([id], |r| f(r))?.collect::<Result<Vec<_>, _>>()?;
        Ok(v.into_iter().next())
    }

    /// UI ko jo poora state chahiye (pending/owe/totals/month stats sab Rust mein calculate).
    fn state_value(&self, from: i64, to: i64, now: i64) -> Result<Value, CoreError> {
        let limit: i64 = self.get_setting("limit".into())?.and_then(|s| s.parse().ok()).unwrap_or(2_500_000);
        let rem: Value = self.get_setting("rem".into())?.and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_else(|| json!({"daily": true, "time": "21:00", "pend": false}));
        let theme = self.get_setting("theme".into())?.unwrap_or_else(|| "system".to_string());
        let c = self.conn.lock().unwrap();
        let mut by_p: HashMap<i64, Vec<Value>> = HashMap::new();
        let mut agg: HashMap<i64, [i64; 4]> = HashMap::new();
        {
            let mut s = c.prepare("SELECT id,person_id,kind,amount,returnable,date,note FROM txns ORDER BY date DESC, id DESC")?;
            let it = s.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?, r.get::<_, i64>(5)?, r.get::<_, String>(6)?)))?;
            for x in it {
                let (id, pid, k, a, rt, d, n) = x?;
                let ag = agg.entry(pid).or_insert([0; 4]);
                match k {
                    0 => { if rt != 0 { ag[0] += a; } }
                    1 => { ag[1] += a; }
                    2 => { ag[2] += a; }
                    _ => { ag[3] += a; }
                }
                by_p.entry(pid).or_default().push(json!({"id": id, "dir": kind_dir(k), "a": a, "r": rt, "n": n, "d": d}));
            }
        }
        let prow = rows(&c, "SELECT id,name FROM people ORDER BY name", |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
        let (mut tp, mut to_pay, mut ts) = (0i64, 0i64, 0i64);
        let mut people = Vec::new();
        for (id, name) in prow {
            let ag = agg.get(&id).copied().unwrap_or([0; 4]);
            let (pend, owe) = ((ag[0] - ag[1]).max(0), (ag[2] - ag[3]).max(0));
            tp += pend; to_pay += owe; ts += ag[1];
            let t = by_p.remove(&id).unwrap_or_default();
            let last = t.iter().filter_map(|x| x["d"].as_i64()).max();
            let ini: String = name.split_whitespace().filter_map(|w| w.chars().next()).take(2).collect::<String>().to_uppercase();
            people.push((pend, owe, name.to_lowercase(), json!({"id": id, "name": name, "t": t, "pend": pend, "owe": owe, "last": last, "ini": ini})));
        }
        people.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)).then(a.2.cmp(&b.2)));
        let people: Vec<Value> = people.into_iter().map(|x| x.3).collect();
        let ex = rows(&c, "SELECT id,category,amount,note,date FROM expenses ORDER BY date DESC, id DESC", |r| Ok(json!({
            "id": r.get::<_, i64>(0)?, "c": r.get::<_, String>(1)?, "a": r.get::<_, i64>(2)?, "n": r.get::<_, String>(3)?, "d": r.get::<_, i64>(4)?})))?;
        let plans = rows(&c, "SELECT id,title,amount,done,date FROM plans ORDER BY done, id", |r| Ok(json!({
            "id": r.get::<_, i64>(0)?, "t": r.get::<_, String>(1)?, "a": r.get::<_, i64>(2)?, "done": r.get::<_, i64>(3)?, "d": r.get::<_, i64>(4)?})))?;
        let mut st = c.prepare("SELECT category, SUM(amount) FROM expenses WHERE date>=?1 AND date<?2 GROUP BY category")?;
        let cats = st.query_map([from, to], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?.collect::<Result<Vec<_>, _>>()?;
        let mut cv: Vec<(String, i64)> = cats;
        cv.sort_by(|a, b| b.1.cmp(&a.1));
        let sp: i64 = cv.iter().map(|x| x.1).sum();
        let mut by = serde_json::Map::new();
        for (k, v) in &cv { by.insert(k.clone(), json!(*v)); }
        let catv: Vec<Value> = cv.iter().map(|(k, v)| json!({"c": k, "a": v,
            "p": if sp > 0 { ((*v as f64) * 100.0 / (sp as f64)).round() as i64 } else { 0 }})).collect();
        let mut rs = c.prepare("SELECT id,category,amount,note,date FROM expenses WHERE date>=?1 AND date<?2 ORDER BY date DESC, id DESC LIMIT 5")?;
        let recent = rs.query_map([from, to], |r| Ok(json!({
            "id": r.get::<_, i64>(0)?, "c": r.get::<_, String>(1)?, "a": r.get::<_, i64>(2)?, "n": r.get::<_, String>(3)?, "d": r.get::<_, i64>(4)?})))?
            .collect::<Result<Vec<_>, _>>()?;
        let pc = if limit > 0 { ((sp as f64) * 100.0 / (limit as f64)).min(100.0) } else { 0.0 };
        let dl = (((to - now) as f64) / 86_400_000.0).ceil().max(1.0) as i64;
        Ok(json!({"limit": limit, "rem": rem, "theme": theme, "people": people, "ex": ex, "plans": plans,
                  "sum": {"tp": tp, "to": to_pay, "ts": ts},
                  "bud": {"sp": sp, "by": by, "cats": catv, "recent": recent, "rem": limit - sp, "pc": pc, "dl": dl}}))
    }
}

impl Db {
    /// Ek hi entry-point: UI har action yahan bhejta hai, naya poora state wapas milta hai.
    pub fn dispatch(&self, name: String, args: String) -> Result<String, CoreError> {
        let a: Value = serde_json::from_str(&args)?;
        let i = |k: &str| a[k].as_i64().unwrap_or(0);
        let s = |k: &str| a[k].as_str().unwrap_or("").to_string();
        let (now, from, to) = (i("now"), i("from"), i("to"));
        let at = if i("at") > 0 { i("at") } else { now };
        let mut removed = Value::Null;
        match name.as_str() {
            "state" => {}
            "export" => return self.export_json(),
            "add_given" => { self.add_given(s("name"), i("a"), i("r") != 0, at, s("n"))?; }
            "add_borrowed" => { self.add_borrowed(s("name"), i("a"), at, s("n"))?; }
            "add_return" => { self.add_return(i("pid"), i("a"), now, s("n"))?; }
            "add_repay" => { self.add_repayment(i("pid"), i("a"), now, s("n"))?; }
            "add_expense" => { self.add_expense(i("a"), s("c"), at, s("n"))?; }
            "upd_txn" => { self.update_txn(i("id"), i("a"), s("n"))?; }
            "upd_expense" => { self.update_expense(i("id"), i("a"), s("c"), s("n"))?; }
            "del_txns" => {
                let ids: Vec<i64> = a["ids"].as_array().map(|v| v.iter().filter_map(|x| x.as_i64()).collect()).unwrap_or_default();
                let mut out = Vec::new();
                for id in ids {
                    let row = self.one("SELECT person_id,kind,amount,returnable,date,note FROM txns WHERE id=?1", id, |r| Ok(json!({
                        "id": id, "p": r.get::<_, i64>(0)?, "dir": kind_dir(r.get::<_, i64>(1)?), "a": r.get::<_, i64>(2)?,
                        "r": r.get::<_, i64>(3)?, "d": r.get::<_, i64>(4)?, "n": r.get::<_, String>(5)?})))?;
                    if let Some(t) = row { out.push(t); }
                    self.delete_txn(id)?;
                }
                removed = json!(out);
            }
            "rest_txns" => {
                for it in a["items"].as_array().cloned().unwrap_or_default() {
                    self.restore_txn(PersonTxn {
                        id: it["id"].as_i64().unwrap_or(0), person_id: it["p"].as_i64().unwrap_or(0),
                        kind: dir_kind(it["dir"].as_str().unwrap_or("G")), amount: it["a"].as_i64().unwrap_or(0),
                        returnable: it["r"].as_i64().unwrap_or(1) != 0, date: it["d"].as_i64().unwrap_or(0),
                        note: it["n"].as_str().unwrap_or("").to_string(),
                    })?;
                }
            }
            "del_expense" => {
                let id = i("id");
                removed = self.one("SELECT category,amount,note,date FROM expenses WHERE id=?1", id, |r| Ok(json!({
                    "id": id, "c": r.get::<_, String>(0)?, "a": r.get::<_, i64>(1)?, "n": r.get::<_, String>(2)?, "d": r.get::<_, i64>(3)?})))?
                    .unwrap_or(Value::Null);
                self.delete_expense(id)?;
            }
            "rest_expense" => {
                let it = &a["item"];
                self.restore_expense(ExpenseItem {
                    id: it["id"].as_i64().unwrap_or(0), amount: it["a"].as_i64().unwrap_or(0),
                    category: it["c"].as_str().unwrap_or("Other").to_string(), date: it["d"].as_i64().unwrap_or(0),
                    note: it["n"].as_str().unwrap_or("").to_string(),
                })?;
            }
            "settle" => { self.settle_person(i("pid"), now)?; }
            "plan_add" => { self.add_plan(s("t"), i("a"), now)?; }
            "plan_upd" => { self.update_plan(i("id"), s("t"), i("a"))?; }
            "plan_tog" => { self.conn.lock().unwrap().execute("UPDATE plans SET done=1-done WHERE id=?1", [i("id")])?; }
            "plan_del" => {
                let id = i("id");
                removed = self.one("SELECT title,amount,done,date FROM plans WHERE id=?1", id, |r| Ok(json!({
                    "id": id, "t": r.get::<_, String>(0)?, "a": r.get::<_, i64>(1)?, "done": r.get::<_, i64>(2)?, "d": r.get::<_, i64>(3)?})))?
                    .unwrap_or(Value::Null);
                self.delete_plan(id)?;
            }
            "plan_rest" => {
                let it = &a["item"];
                self.restore_plan(PlanItem {
                    id: it["id"].as_i64().unwrap_or(0), title: it["t"].as_str().unwrap_or("").to_string(),
                    amount: it["a"].as_i64().unwrap_or(0), done: it["done"].as_i64().unwrap_or(0) != 0, date: it["d"].as_i64().unwrap_or(0),
                })?;
            }
            "set_limit" => { self.set_monthly_limit(i("a"))?; }
            "set_rem" => {
                let v = json!({"daily": a["daily"].as_bool().unwrap_or(true), "time": s("time"), "pend": a["pend"].as_bool().unwrap_or(false)});
                self.set_setting("rem".into(), v.to_string())?;
            }
            "set_theme" => { self.set_setting("theme".into(), s("k"))?; }
            "restore" => { self.import_json(s("data"))?; }
            other => return Err(CoreError::Invalid(format!("unknown op {}", other))),
        }
        let mut st = self.state_value(from, to, now)?;
        if !removed.is_null() { st["removed"] = removed; }
        Ok(st.to_string())
    }
}

// ---------- JNI: Kotlin se seedha (JNA/uniffi ke bina) ----------
static DB: OnceLock<Arc<Db>> = OnceLock::new();

#[no_mangle]
pub extern "system" fn Java_com_reeve_app_Native_open(mut env: jni::JNIEnv, _c: jni::objects::JClass, path: jni::objects::JString) -> jni::sys::jboolean {
    let p: String = env.get_string(&path).map(|s| s.into()).unwrap_or_default();
    match Db::open(p) {
        Ok(d) => { let _ = DB.set(d); jni::sys::JNI_TRUE }
        Err(_) => jni::sys::JNI_FALSE,
    }
}

#[no_mangle]
pub extern "system" fn Java_com_reeve_app_Native_dispatch(mut env: jni::JNIEnv, _c: jni::objects::JClass, name: jni::objects::JString, args: jni::objects::JString) -> jni::sys::jstring {
    let n: String = env.get_string(&name).map(|s| s.into()).unwrap_or_default();
    let a: String = env.get_string(&args).map(|s| s.into()).unwrap_or_default();
    let out = match DB.get() {
        Some(d) => d.dispatch(n, a).unwrap_or_else(|e| format!("{{\"error\":\"{}\"}}", e.to_string().replace(['"', '\n', '\\'], " "))),
        None => "{\"error\":\"db not open\"}".to_string(),
    };
    env.new_string(out).map(|j| j.into_raw()).unwrap_or(std::ptr::null_mut())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn db() -> Arc<Db> { Db::open(":memory:".into()).unwrap() }

    #[test]
    fn partial_return_and_gift() {
        let d = db();
        d.add_given("Rahul".into(), 1_000_000, true, 1, "".into()).unwrap();
        d.add_given("rahul".into(), 50_000, false, 2, "gift".into()).unwrap();
        let pid = d.list_people().unwrap()[0].id;
        d.add_return(pid, 300_000, 3, "".into()).unwrap();
        assert_eq!(d.list_people().unwrap().len(), 1);
        assert_eq!(d.list_people().unwrap()[0].pending, 700_000);
    }
    #[test]
    fn settle_is_idempotent_and_clamped() {
        let d = db();
        let pid = d.add_given("Neha".into(), 500_000, true, 1, "".into()).unwrap();
        assert_eq!(d.settle_person(pid, 2).unwrap(), 500_000);
        assert_eq!(d.settle_person(pid, 3).unwrap(), 0);
        d.add_return(pid, 100_000, 4, "".into()).unwrap();
        assert_eq!(d.list_people().unwrap()[0].pending, 0);
    }
    #[test]
    fn borrowed_and_repaid() {
        let d = db();
        let pid = d.add_borrowed("Amit".into(), 200_000, 1, "".into()).unwrap();
        assert_eq!(d.list_people().unwrap()[0].to_pay, 200_000);
        d.add_repayment(pid, 50_000, 2, "".into()).unwrap();
        assert_eq!(d.list_people().unwrap()[0].to_pay, 150_000);
        assert_eq!(d.settle_person(pid, 3).unwrap(), 150_000);
        assert_eq!(d.list_people().unwrap()[0].to_pay, 0);
    }
    #[test]
    fn plans_work() {
        let d = db();
        d.add_plan("Shoes".into(), 250_000, 10).unwrap();
        let id = d.list_plans(0, 100).unwrap()[0].id;
        d.set_plan_done(id, true).unwrap();
        assert!(d.list_plans(0, 100).unwrap()[0].done);
        let d2 = db();
        d2.import_json(d.export_json().unwrap()).unwrap();
        assert_eq!(d2.list_plans(0, 100).unwrap().len(), 1);
    }
    #[test]
    fn dispatch_flow() {
        let d = db();
        let r = d.dispatch("add_given".into(), r#"{"name":"A","a":100000,"r":1,"n":"x","now":5,"from":0,"to":10}"#.into()).unwrap();
        let v: Value = serde_json::from_str(&r).unwrap();
        assert_eq!(v["sum"]["tp"], 100000);
        let r2 = d.dispatch("settle".into(), r#"{"pid":1,"now":6,"from":0,"to":10}"#.into()).unwrap();
        let v2: Value = serde_json::from_str(&r2).unwrap();
        assert_eq!(v2["people"][0]["pend"], 0);
    }
    #[test]
    fn budget_and_backup_roundtrip() {
        let d = db();
        d.set_monthly_limit(2_500_000).unwrap();
        d.add_expense(420_000, "Food".into(), 10, "".into()).unwrap();
        d.add_expense(260_000, "Travel".into(), 11, "".into()).unwrap();
        let m = d.monthly_summary(0, 100).unwrap();
        assert_eq!((m.limit, m.spent), (2_500_000, 680_000));
        let j = d.export_json().unwrap();
        let d2 = db();
        d2.import_json(j).unwrap();
        assert_eq!(d2.monthly_summary(0, 100).unwrap().spent, 680_000);
    }
}
