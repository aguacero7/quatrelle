// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 the ArtCraft Team and the MailCraft contributors
// Copyright (c) 2026 Didier Gaudin
//! Quatrelle on the command line.
//!
//! ```text
//! quatrelle-cli [--data DIR] <command>
//!   sample                         create the local sample mailbox in DIR
//!   accounts                       list accounts and folders
//!   add --email E [--name N] [--username U] [--imap HOST:PORT] [--smtp HOST:PORT]
//!       [--imap-security tls|starttls|none] [--smtp-security tls|starttls|none]
//!       [--jmap SESSION-URL]   (a JMAP account instead of IMAP and SMTP)
//!       [--accept-found]       (use servers found through DNS records alone)
//!                                  add an account (servers guessed from the address)
//!   test [--account ID]            sign in to IMAP and list the folders
//!   sync [--account ID]            download new mail into the cache
//!   list [--account ID] [--folder PATH] [--limit N]
//!   read KEY                       print a message (KEY from `list`)
//!   search QUERY                   search the cache (from:, subject:, has:attachment…)
//!   send --to ADDR --subject S --body TEXT [--account ID] [--attach FILE]
//!   commands                       every engine command, as JSON
//!   run ID [JSON]                  run an engine command against the cache (its changes
//!                                  to mail go to the server with the next `sync`)
//!   teams check [--client ID] [--tenant ID] [--write CHAT] [--files CHAT] [--hour] [--call CHAT]
//!                                  sign in to Microsoft 365 and check what Graph gives of
//!                                  Teams chats: numbers only (docs/teams.md)
//!   teams check --channels         the same for Teams' teams and channels, reading only
//!   --version                      print the version
//! ```
//!
//! Passwords are read from `QUATRELLE_PASSWORD` or asked for on the terminal; the CLI never
//! stores them.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

use std::collections::HashSet;
use std::io::{BufRead, Write};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Duration, Instant};

use quatrelle_engine::Session;
use quatrelle_engine::model::dates::{Clock, full_time};
use quatrelle_engine::model::job::Secret;
use quatrelle_engine::model::{Event, Job, SyncStatus};
use quatrelle_engine::store::Store;
use quatrelle_net::worker::{MemoryCredentials, Pool};
use serde_json::{Value, json};

mod teams;
#[cfg(windows)]
mod windows_program;

// Output that a closed pipe can't turn into a panic (`quatrelle-cli list | head` closes it
// early; `println!` panicked there).
// What's printed is made printable first (`printable`): a subject, a sender, a folder's name or
// a server's error can't drive the terminal.
macro_rules! outln {
    ($($t:tt)*) => {{
        let _ = writeln!(std::io::stdout(), "{}", crate::printable(&format!($($t)*)));
    }};
}
macro_rules! errln {
    ($($t:tt)*) => {{
        let _ = writeln!(std::io::stderr(), "{}", crate::printable(&format!($($t)*)));
    }};
}

/// `text` as it's shown in a terminal: a control character in it (an escape, a lone carriage
/// return, one of C1's) written as its escape (`\\u{1b}`), so mail and what a server says can't
/// move the cursor, change the colours, retitle the window or rewrite a line that was printed
/// (a subject is a header anyone sends, and its encoded words decode to any character). Line
/// ends and tabs stay. The log does it too.
pub(crate) fn printable(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let kept = !c.is_control() || matches!(c, '\n' | '\t') || (c == '\r' && chars.peek() == Some(&'\n'));
        if kept {
            out.push(c);
        } else {
            out.extend(c.escape_default());
        }
    }
    out
}

struct Args {
    rest: Vec<String>,
}

impl Args {
    fn opt(&self, name: &str) -> Option<String> {
        self.rest.iter().position(|a| a == name).and_then(|i| self.rest.get(i + 1)).cloned()
    }
    /// A switch given (`--headers`); it goes after the positional arguments.
    fn flag(&self, name: &str) -> bool {
        self.rest.iter().any(|a| a == name)
    }
    fn positional(&self, n: usize) -> Option<String> {
        let mut skip = false;
        let mut i = 0;
        for a in &self.rest {
            if skip {
                skip = false;
                continue;
            }
            if a.starts_with("--") {
                skip = true;
                continue;
            }
            if i == n {
                return Some(a.clone());
            }
            i += 1;
        }
        None
    }
}

fn clock() -> Clock {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX));
    let offset = jiff::Timestamp::from_second(now).map_or(0, |at| jiff::tz::TimeZone::system().to_offset(at).seconds());
    let zone = iana_time_zone::get_timezone().ok().and_then(|z| quatrelle_engine::model::zone::Zone::named(&z));
    Clock::new(now, offset).in_zone(zone.filter(|z| z.offset_at(now) == i64::from(offset)))
}

fn password(prompt_for: &str) -> Result<String, String> {
    if let Ok(p) = std::env::var("QUATRELLE_PASSWORD")
        && !p.is_empty()
    {
        return Ok(p);
    }
    let _ = write!(std::io::stderr(), "{}", printable(&format!("Password for {prompt_for}: ")));
    let _ = std::io::stderr().flush();
    let mut line = String::new();
    std::io::stdin().lock().read_line(&mut line).map_err(|e| e.to_string())?;
    let p = line.trim_end_matches(['\r', '\n']).to_string();
    if p.is_empty() { Err("no password given".into()) } else { Ok(p) }
}

fn pick_account(s: &Session, args: &Args) -> Result<String, String> {
    match args.opt("--account") {
        Some(a) if s.account(&a).is_some() => Ok(a),
        Some(a) => Err(format!("no account `{a}` (see `accounts`)")),
        None => s
            .accounts
            .iter()
            .find(|a| !a.is_local())
            .or(s.accounts.first())
            .map(|a| a.config.id.clone())
            .ok_or_else(|| "no accounts yet: use `add`".into()),
    }
}

/// Start the account's worker and run until `done` says so (or the timeout passes), printing
/// progress and feeding events to the session.
fn drive(s: &mut Session, pool: &mut Pool, timeout: Duration, mut done: impl FnMut(&Event) -> Option<Result<(), String>>) -> Result<(), String> {
    for j in s.take_jobs() {
        pool.submit(j);
    }
    let end = Instant::now() + timeout;
    while Instant::now() < end {
        let Some(e) = pool.wait(Duration::from_millis(250)) else { continue };
        if let Some(line) = progress(&e) {
            errln!("{line}");
        }
        let verdict = done(&e);
        s.apply(e);
        for j in s.take_jobs() {
            pool.submit(j);
        }
        if let Some(v) = verdict {
            return v;
        }
    }
    Err("timed out".into())
}

fn start(s: &mut Session, store: &Store, account: &str) -> Result<Pool, String> {
    let config = s.account(account).map(|a| a.config.clone()).ok_or("no such account")?;
    if config.is_local() {
        return Err("the sample account has no server".into());
    }
    let pw = password(&config.email)?;
    let mut pool = Pool::new(store.clone(), Arc::new(MemoryCredentials::default()));
    pool.opts.parallel = 2;
    // Session::open queued Start jobs without passwords; replace them with one that has it.
    let _ = s.take_jobs();
    pool.submit(Job::Start { account: config, password: Some(Secret(pw)) });
    Ok(pool)
}

/// A message `compose.send` held to be looked at first: why, as an error (nothing was sent).
fn held(answer: &Value) -> Result<(), String> {
    let Some(found) = answer.get("check").and_then(Value::as_array) else { return Ok(()) };
    let why: Vec<String> = found
        .iter()
        .map(|c| match c["kind"].as_str() {
            Some("lookalike") => {
                format!(
                    "{} looks like an address at {}, but isn't one",
                    c["address"].as_str().unwrap_or_default(),
                    c["like"].as_str().unwrap_or_default()
                )
            }
            Some("exposed") => format!("{} people who may not know each other would all see each other's addresses", c["count"]),
            Some("missingAttachment") => "the message says something is attached, but nothing is (--attach FILE adds one)".into(),
            _ => c.to_string(),
        })
        .collect();
    Err(format!("not sent: {}; add --checked to send it anyway", why.join("; ")))
}

fn print(v: &Value) {
    outln!("{}", serde_json::to_string_pretty(v).unwrap_or_default());
}

/// `--version`: the version, plus the commit and date of release builds (packaging/common.sh).
fn version_line() -> String {
    let v = format!("quatrelle-cli {}", env!("CARGO_PKG_VERSION"));
    match (option_env!("QUATRELLE_BUILD_SHA"), option_env!("QUATRELLE_BUILD_DATE")) {
        (Some(sha), Some(date)) if !sha.is_empty() => format!("{v} ({}, {date})", sha.get(..9).unwrap_or(sha)),
        _ => v,
    }
}

fn run() -> Result<(), String> {
    // `args()` panics on an argument that isn't Unicode (a file name in another encoding).
    let raw: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    if raw.iter().any(|a| a == "--version" || a == "-V") {
        outln!("{}", version_line());
        return Ok(());
    }
    let args = Args { rest: raw };
    // Teams' check touches no data folder: nothing of it is written to disk.
    if args.positional(0).as_deref() == Some("teams")
        && let Some(at) = args.rest.iter().position(|a| a == "teams")
    {
        return teams::run(args.rest.get(at + 1..).unwrap_or_default());
    }
    let root =
        args.opt("--data").map(std::path::PathBuf::from).or_else(quatrelle_engine::store::default_root).ok_or("no data folder: pass --data DIR")?;
    // The same data files as the app: in Documents\Quatrelle Files (or where they were moved),
    // or beside a folder given with --data.
    let files = match (args.opt("--data"), quatrelle_engine::store::env_data_dir()) {
        (None, None) => quatrelle_engine::store::location::files_dir(&root),
        _ => root.join(quatrelle_engine::store::location::FILES_FOLDER),
    };
    let store = Store::open_packed(&root, &files).map_err(|e| e.to_string())?;
    let cmd = args.positional(0).unwrap_or_else(|| "help".into());
    if cmd == "sample" {
        let c = clock();
        let made = quatrelle_engine::sample::seed_if_empty_at(&store, c.now, i64::from(c.offset)).map_err(|e| e.to_string())?;
        outln!("{}", if made { format!("sample mailbox created in {}", root.display()) } else { "the data folder already has accounts".into() });
        return Ok(());
    }
    let mut s = Session::open(Some(store.clone()), clock());
    // The list of accounts couldn't be read: none shown, and nothing that changes them goes on.
    if cmd != "commands"
        && let Some(why) = &s.accounts_unread
    {
        return Err(format!("{}: {why}", quatrelle_engine::ACCOUNTS_UNREAD));
    }
    // An account's data file the app has open can't be read here: say so, where its folders came
    // out empty (found testing issue #20).
    for a in &s.accounts {
        if let Err(e) = store.load_folders(&a.config.id)
            && e.to_string().contains("another copy of Quatrelle")
        {
            // The data file's own words, without the file inside it that was asked for.
            let e = e.to_string();
            return Err(format!("{}: close Quatrelle first", e.split_once(": ").map_or(e.as_str(), |(_, rest)| rest)));
        }
    }
    match cmd.as_str() {
        "accounts" => print(&s.run("account.list", &json!({})).map_err(|e| e.to_string())?),
        "commands" => print(&s.registry().describe()),
        "add" => {
            let email = args.opt("--email").ok_or("--email is required")?;
            let mut p = json!({"email": email});
            for (flag, key) in [
                ("--name", "name"),
                ("--username", "username"),
                ("--imap-security", "imapSecurity"),
                ("--smtp-security", "smtpSecurity"),
                ("--jmap", "jmap"),
            ] {
                if let Some(v) = args.opt(flag) {
                    p[key] = json!(v);
                }
            }
            // No servers given: look them up (the domain's autoconfig, the ISP database, DNS).
            if args.opt("--imap").is_none() && args.opt("--smtp").is_none() && args.opt("--jmap").is_none() {
                match quatrelle_net::autoconfig::discover(&email) {
                    // Found through DNS records nothing vouches for: shown, and used only once
                    // accepted (the password would go to them).
                    Some(f) if f.unverified && !args.flag("--accept-found") => {
                        return Err(format!(
                            "the servers found for this address came from DNS records nothing vouches for: {}:{} (incoming) and {}:{} (outgoing). If they are your mail provider's, add --accept-found; otherwise give --imap and --smtp",
                            f.config.imap.host, f.config.imap.port, f.config.smtp.host, f.config.smtp.port
                        ));
                    }
                    Some(f) => {
                        errln!("settings found: {}", f.source);
                        p["imapHost"] = json!(f.config.imap.host);
                        p["imapPort"] = json!(f.config.imap.port);
                        p["imapSecurity"] = json!(f.config.imap.security.code());
                        p["smtpHost"] = json!(f.config.smtp.host);
                        p["smtpPort"] = json!(f.config.smtp.port);
                        p["smtpSecurity"] = json!(f.config.smtp.security.code());
                        if args.opt("--username").is_none() {
                            p["username"] = json!(f.config.username);
                        }
                    }
                    None => errln!("no published settings for this domain: guessing (check with `accounts`)"),
                }
            }
            for (flag, host, port) in [("--imap", "imapHost", "imapPort"), ("--smtp", "smtpHost", "smtpPort")] {
                if let Some(v) = args.opt(flag) {
                    let (h, n) = v.rsplit_once(':').ok_or(format!("{flag} wants HOST:PORT"))?;
                    p[host] = json!(h);
                    p[port] = json!(n.parse::<u16>().map_err(|_| format!("{flag}: bad port"))?);
                }
            }
            // The CLI never stores passwords: `test`, `sync` and `send` ask each time.
            p["deferSignIn"] = json!(true);
            let r = s.run("account.add", &p).map_err(|e| e.to_string())?;
            print(&r);
            print(&s.run("account.list", &json!({})).map_err(|e| e.to_string())?);
        }
        "test" | "sync" => {
            let account = pick_account(&s, &args)?;
            let mut pool = start(&mut s, &store, &account)?;
            let test = cmd == "test";
            let timeout = Duration::from_secs(args.opt("--timeout").and_then(|t| t.parse().ok()).unwrap_or(if test { 60 } else { 900 }));
            let mut folders_seen = false;
            drive(&mut s, &mut pool, timeout, |e| match e {
                Event::Folders { folders, .. } if test && !folders_seen => {
                    folders_seen = true;
                    outln!("signed in; {} folders:", folders.len());
                    for f in folders {
                        outln!("  {:<10} {}", f.role.code(), quatrelle_engine::model::utf7::decode(&f.path));
                    }
                    Some(Ok(()))
                }
                Event::Status { status: SyncStatus::Online { .. }, .. } => Some(Ok(())),
                Event::Status { status: SyncStatus::NeedsPassword { error }, .. } => Some(Err(format!("sign-in failed: {error}"))),
                // Waits for an answer, as for a password: nothing more comes until then.
                Event::Status { status: SyncStatus::NeedsTrust { site }, .. } => Some(Err(format!("{site} isn't allowed for this account"))),
                _ => None,
            })?;
            if !test {
                print(&s.run("account.list", &json!({})).map_err(|e| e.to_string())?);
            }
        }
        "rules" => {
            if args.positional(1).as_deref() != Some("audit") {
                return Err("usage: quatrelle-cli rules audit [--account X] [--json] [--timeout N]".into());
            }
            let account = pick_account(&s, &args)?;
            let mut pool = start(&mut s, &store, &account)?;
            // Queues the read; the answer here is the last audit's.
            s.run("security.rules.audit", &json!({"account": account})).map_err(|e| e.to_string())?;
            let timeout = Duration::from_secs(args.opt("--timeout").and_then(|t| t.parse().ok()).unwrap_or(120));
            let acc = account.clone();
            drive(&mut s, &mut pool, timeout, |e| match e {
                Event::ServerRules { account, .. } if *account == acc => Some(Ok(())),
                Event::SignalsFetched { account, .. } if *account == acc => Some(Ok(())),
                Event::Status { status: SyncStatus::NeedsPassword { error }, .. } => Some(Err(format!("sign-in failed: {error}"))),
                Event::Status { status: SyncStatus::NeedsTrust { site }, .. } => Some(Err(format!("{site} isn't allowed for this account"))),
                _ => None,
            })?;
            let report = s.run("security.rules.audit", &json!({"account": account})).map_err(|e| e.to_string())?;
            if args.flag("--json") {
                print(&report);
            } else {
                outln!("account {account}: {} rules on the server, watch {}", report["rules"], report["state"]);
                if let Some(err) = report["lastError"].as_str() {
                    outln!("  last error: {err}");
                }
                let findings = report["findings"].as_array().cloned().unwrap_or_default();
                if findings.is_empty() {
                    outln!("  no rule finding");
                }
                for f in &findings {
                    outln!(
                        "  {} {} \"{}\": {}",
                        f["severity"].as_str().unwrap_or("?"),
                        f["change"].as_str().unwrap_or("?"),
                        f["ruleName"].as_str().unwrap_or(""),
                        f["reasons"]
                    );
                }
                if let Some(states) = report["signalStates"].as_object() {
                    for (signal, state) in states {
                        outln!("  signal {signal}: {state}");
                    }
                }
                let signal_findings = report["signalFindings"].as_array().cloned().unwrap_or_default();
                for f in &signal_findings {
                    outln!(
                        "  {} {} [{}] {}",
                        f["severity"].as_str().unwrap_or("?"),
                        f["change"].as_str().unwrap_or("?"),
                        f["signal"].as_str().unwrap_or(""),
                        f["reason"]
                    );
                }
                if findings.is_empty() && signal_findings.is_empty() {
                    outln!("  no finding");
                }
            }
            // The fraud watch's findings (bank account numbers, vanished messages) too.
            let fraud = s.run("security.fraud.report", &json!({"account": account})).map_err(|e| e.to_string())?;
            if args.flag("--json") {
                let mut report = report.clone();
                report["fraud"] = fraud.clone();
                print(&report);
            } else {
                for f in fraud["findings"].as_array().into_iter().flatten() {
                    outln!("  {} fraud: {}", f["severity"].as_str().unwrap_or("?"), f["kind"]);
                }
                for v in fraud["vanished"].as_array().into_iter().flatten() {
                    outln!("  vanished: {} from {}", v["at"], v["folder"]);
                }
            }
            // A Critical finding means a non-zero exit, for scripts.
            let critical = |fs: &serde_json::Value| fs.as_array().is_some_and(|fs| fs.iter().any(|f| f["severity"] == "critical"));
            if critical(&report["findings"]) || critical(&report["signalFindings"]) || critical(&fraud["findings"]) {
                std::process::exit(2);
            }
        }
        "list" => {
            if let Some(folder) = args.opt("--folder") {
                let account = pick_account(&s, &args)?;
                s.run("folder.open", &json!({"account": account, "folder": folder})).map_err(|e| e.to_string())?;
            } else if let Some(a) = args.opt("--account") {
                let inbox = s
                    .account(&a)
                    .and_then(|x| x.folder(quatrelle_engine::model::FolderRole::Inbox))
                    .map(|f| f.path.clone())
                    .unwrap_or_else(|| "INBOX".into());
                s.run("folder.open", &json!({"account": a, "folder": inbox})).map_err(|e| e.to_string())?;
            }
            let limit = args.opt("--limit").and_then(|l| l.parse::<u64>().ok()).unwrap_or(30);
            let r = s.run("list.messages", &json!({"limit": limit})).map_err(|e| e.to_string())?;
            outln!("{} ({} messages)", r["view"].as_str().unwrap_or(""), r["total"]);
            for m in r["messages"].as_array().into_iter().flatten() {
                let mark = if m["unread"].as_bool() == Some(true) { "●" } else { " " };
                let flag = if m["flagged"].as_bool() == Some(true) {
                    "⚑"
                } else if m["complete"].as_bool() == Some(true) {
                    "✓"
                } else {
                    " "
                };
                let att = if m["attachments"].as_bool() == Some(true) { "📎" } else { "  " };
                let when = full_time(m["date"].as_i64().unwrap_or(0), &s.clock);
                // Who it's from doesn't add up, or it's from outside the organisation (issue #29).
                let check = if m["senderWarning"].as_bool() == Some(true) { "⚠ " } else { "" };
                let external = if m["external"].as_bool() == Some(true) { " [External]" } else { "" };
                outln!(
                    "{mark}{flag}{att} {when}  {check}{:<28}  {}{external}",
                    m["from"].as_str().unwrap_or(""),
                    m["subject"].as_str().unwrap_or("")
                );
                outln!("      key: {}", m["key"].as_str().unwrap_or(""));
            }
        }
        "read" => {
            let key = args.positional(1).ok_or("read KEY")?;
            let k = quatrelle_engine::model::MessageKey::from_id(&key).ok_or("bad key")?;
            s.open_view(quatrelle_engine::View::Folder { account: k.account.clone(), folder: k.folder.clone() });
            let mut r = s.run("message.read", &json!({"key": key})).map_err(|e| e.to_string())?;
            if r.get("pending").is_some() {
                // Not cached: download it.
                let mut pool = start(&mut s, &store, &k.account)?;
                pool.submit(Job::FetchBody { key: k.clone() });
                drive(&mut s, &mut pool, Duration::from_secs(120), |e| match e {
                    Event::Body { key, .. } if *key == k => Some(Ok(())),
                    Event::BodyFailed { key, error } if *key == k => Some(Err(error.clone())),
                    _ => None,
                })?;
                r = s.run("message.read", &json!({})).map_err(|e| e.to_string())?;
            }
            let external = if r["external"].as_bool() == Some(true) { " [External]" } else { "" };
            outln!("From:    {}{external}", r["from"].as_str().unwrap_or(""));
            if let Some(w) = r.get("warning").filter(|w| !w.is_null()) {
                outln!("Careful: {}", sender_warning_text(w));
            }
            outln!("To:      {}", r["to"].as_str().unwrap_or(""));
            if r["cc"].as_str().is_some_and(|c| !c.is_empty()) {
                outln!("Cc:      {}", r["cc"].as_str().unwrap_or(""));
            }
            outln!("Date:    {}", full_time(r["date"].as_i64().unwrap_or(0), &s.clock));
            outln!("Subject: {}", r["subject"].as_str().unwrap_or(""));
            for a in r["attachments"].as_array().into_iter().flatten() {
                outln!("Attached: [{}] {} ({}, {} bytes)", a["index"], a["name"].as_str().unwrap_or(""), a["mime"].as_str().unwrap_or(""), a["size"]);
            }
            outln!("\n{}", r["text"].as_str().unwrap_or(""));
        }
        "source" => {
            // A message as it came, headers and all (issue #27): what View message source shows.
            let key = args.positional(1).ok_or("source KEY")?;
            let k = quatrelle_engine::model::MessageKey::from_id(&key).ok_or("bad key")?;
            s.open_view(quatrelle_engine::View::Folder { account: k.account.clone(), folder: k.folder.clone() });
            let params = json!({"key": key, "headers": args.flag("--headers")});
            let mut r = s.run("message.source", &params).map_err(|e| e.to_string())?;
            if r["pending"].as_bool() == Some(true) {
                // Not cached: download it, whole (Exchange's text first comes as another event).
                let mut pool = start(&mut s, &store, &k.account)?;
                pool.submit(Job::FetchBody { key: k.clone() });
                drive(&mut s, &mut pool, Duration::from_secs(300), |e| match e {
                    Event::Body { key, .. } if *key == k => Some(Ok(())),
                    Event::BodyFailed { key, error } if *key == k => Some(Err(error.clone())),
                    _ => None,
                })?;
                r = s.run("message.source", &params).map_err(|e| e.to_string())?;
            }
            if let Some(e) = r["error"].as_str() {
                return Err(e.to_string());
            }
            let _ = write!(std::io::stdout(), "{}", printable(r["text"].as_str().unwrap_or("")));
            if r["truncated"].as_bool() == Some(true) {
                errln!("(only the start of {} bytes is shown)", r["size"]);
            }
        }
        "search" => {
            let q = args.positional(1).ok_or("search QUERY")?;
            let r = s.run("search.run", &json!({"query": q})).map_err(|e| e.to_string())?;
            outln!("{} results", r["results"]);
            let r = s.run("list.messages", &json!({"limit": 50})).map_err(|e| e.to_string())?;
            for m in r["messages"].as_array().into_iter().flatten() {
                outln!(
                    "{}  {:<28}  {}\n      key: {}",
                    full_time(m["date"].as_i64().unwrap_or(0), &s.clock),
                    m["from"].as_str().unwrap_or(""),
                    m["subject"].as_str().unwrap_or(""),
                    m["key"].as_str().unwrap_or("")
                );
            }
        }
        "send" => {
            let account = pick_account(&s, &args)?;
            s.run("mail.new", &json!({"account": account})).map_err(|e| e.to_string())?;
            let body = args.opt("--body").unwrap_or_default();
            s.run("compose.update", &json!({"to": args.opt("--to").ok_or("--to is required")?, "cc": args.opt("--cc").unwrap_or_default(), "subject": args.opt("--subject").unwrap_or_default(), "body": body}))
                .map_err(|e| e.to_string())?;
            if let Some(f) = args.opt("--attach") {
                s.run("compose.attach", &json!({"path": f})).map_err(|e| e.to_string())?;
            }
            let local = s.account(&account).is_some_and(|a| a.is_local());
            // Sent even if a check holds it, once looked at (`--checked`).
            let send = json!({"allowEmptySubject": true, "checked": args.flag("--checked")});
            if local {
                let sent = s.run("compose.send", &send).map_err(|e| e.to_string())?;
                held(&sent)?;
                print(&sent);
                return Ok(());
            }
            let mut pool = start(&mut s, &store, &account)?;
            let sending = s.run("compose.send", &send).map_err(|e| e.to_string())?;
            // Held to be looked at: said at once, nothing sent (it waited for a send that never came).
            held(&sending)?;
            let me = sending["sending"].as_u64();
            // This message's word only: one waiting in the Outbox goes out as the account connects,
            // and its word ended the wait before this one was sent (issue #19's testing).
            drive(&mut s, &mut pool, Duration::from_secs(180), |e| match e {
                Event::Sent { id, .. } if Some(*id) == me => Some(Ok(())),
                Event::SendFailed { id, error, .. } if Some(*id) == me => Some(Err(error.clone())),
                // Kept in the Outbox to go later (it waited there unsaid until the time ran out).
                Event::Queued { id, error, .. } if Some(*id) == me => Some(Err(format!("not sent yet, kept in the Outbox: {error}"))),
                _ => None,
            })?;
            outln!("sent");
            // The copy in Sent Items is filed after the message goes (issue #19: the CLI stopped
            // before, and none was kept): wait for it, or for word it couldn't be.
            let mut sent = s.account(&account).and_then(|a| a.folder(quatrelle_engine::model::FolderRole::Sent)).map(|f| f.path.clone());
            let filed = drive(&mut s, &mut pool, Duration::from_secs(60), |e| match e {
                Event::Folders { folders, .. } => {
                    if let Some(f) = folders.iter().find(|f| f.role == quatrelle_engine::model::FolderRole::Sent) {
                        sent = Some(f.path.clone());
                    }
                    None
                }
                Event::FolderChanged { folder, .. } | Event::FolderSynced { folder, .. } if sent.as_deref() == Some(folder.as_str()) => Some(Ok(())),
                Event::Notice { message, .. } if message.contains("no copy was saved") => Some(Err(message.clone())),
                _ => None,
            });
            match (filed, s.account(&account).and_then(|a| a.folder(quatrelle_engine::model::FolderRole::Sent))) {
                (Ok(()), Some(f)) => outln!("a copy is in {}", quatrelle_engine::model::utf7::decode(&f.path)),
                (Ok(()), None) => {}
                (Err(e), _) => errln!("note: {e}"),
            }
        }
        "run" => {
            let id = args.positional(1).ok_or("run ID [JSON]")?;
            let params: Value = match args.positional(2) {
                Some(p) => serde_json::from_str(&p).map_err(|e| format!("params: {e}"))?,
                None => json!({}),
            };
            print(&s.run(&id, &params).map_err(|e| e.to_string())?);
            // Calendars subscribed to by their links (issue #7) are read now, needing no account's
            // sign-in: what came of each is said.
            let (calendars, jobs): (Vec<Job>, Vec<Job>) = s.take_jobs().into_iter().partition(|j| matches!(j, Job::FetchCalendar { .. }));
            if !calendars.is_empty() {
                let mut pool = Pool::new(store.clone(), Arc::new(MemoryCredentials::default()));
                let mut waiting: Vec<String> = calendars
                    .iter()
                    .filter_map(|j| if let Job::FetchCalendar { calendar, .. } = j { Some(calendar.clone()) } else { None })
                    .collect();
                for j in calendars {
                    pool.submit(j);
                }
                let end = Instant::now() + Duration::from_secs(120);
                while !waiting.is_empty() && Instant::now() < end {
                    let Some(e) = pool.wait(Duration::from_millis(250)) else { continue };
                    if let Event::CalendarFetched { account, calendar, error, unchanged, .. } = &e {
                        waiting.retain(|c| c != calendar);
                        let (account, calendar) = (account.clone(), calendar.clone());
                        let (error, unchanged) = (error.clone(), *unchanged);
                        s.apply(e);
                        let events = s.pim.get(&account).map_or(0, |p| p.events.iter().filter(|x| x.calendar == calendar).count());
                        let name = s
                            .pim
                            .get(&account)
                            .and_then(|p| p.calendars.iter().find(|c| c.id == calendar))
                            .map(|c| c.name.clone())
                            .unwrap_or_default();
                        match error {
                            Some(e) => errln!("{name}: couldn't be read: {e}"),
                            None if unchanged => errln!("{name}: unchanged, {events} event(s)"),
                            None => errln!("{name}: read, {events} event(s)"),
                        }
                    }
                }
                if !waiting.is_empty() {
                    errln!("{} calendar(s) didn't answer in time", waiting.len());
                }
            }
            let (queued, other) = keep_changes(&store, jobs)?;
            if queued > 0 {
                errln!("{queued} change(s) queued for the server: `sync` sends them");
            }
            // Imports, exports and data-file work run in the app, as before: a PST that isn't
            // there would fail here and take the account it opened with it.
            let (other, skipped): (Vec<Job>, Vec<Job>) = other.into_iter().partition(|j| {
                !matches!(
                    j,
                    Job::ImportPst { .. }
                        | Job::StopImport { .. }
                        | Job::ResumeImport { .. }
                        | Job::ExportPst { .. }
                        | Job::CompactDataFile { .. }
                        | Job::ReadMessageFile { .. }
                )
            });
            if !skipped.is_empty() {
                errln!("{} import/export job(s) skipped: they run in the app", skipped.len());
            }
            if !other.is_empty() {
                run_network_jobs(&mut s, &store, other);
            }
        }
        _ => {
            outln!("{}", include_str!("help.txt"));
        }
    }
    Ok(())
}

/// Run the network jobs a command queued (an event made pushed to its calendar, an answer to an
/// invitation sent): each account they belong to is started with its password and waited for
/// until it's online, or 45 s, since the pool drops a DAV job whose account has no worker yet;
/// then the jobs go, and what comes back is applied (90 s at most, or 10 s without news).
fn run_network_jobs(s: &mut Session, store: &Store, jobs: Vec<Job>) {
    errln!("running {} network job(s)…", jobs.len());
    let mut pool = Pool::new(store.clone(), Arc::new(MemoryCredentials::default()));
    pool.opts.parallel = 4;
    let (mut seen, mut waiting) = (HashSet::new(), HashSet::new());
    for j in &jobs {
        let a = j.account().to_string();
        if !seen.insert(a.clone()) {
            continue;
        }
        let Some(cfg) = s.account(&a).map(|x| x.config.clone()) else { continue };
        if cfg.is_local() {
            continue;
        }
        match password(&cfg.email) {
            Ok(pw) => {
                pool.submit(Job::Start { account: cfg, password: Some(Secret(pw)) });
                waiting.insert(a);
            }
            Err(e) => errln!("no password for {a}: {e}"),
        }
    }
    // An account online, or one that won't be (a refused password, a site not trusted), is
    // waited for no longer.
    let started = Instant::now() + Duration::from_secs(45);
    while Instant::now() < started && !waiting.is_empty() {
        let Some(e) = pool.wait(Duration::from_millis(500)) else { continue };
        if let Event::Status { account, status: SyncStatus::Online { .. } | SyncStatus::NeedsPassword { .. } | SyncStatus::NeedsTrust { .. } } = &e {
            waiting.remove(account);
        }
        applied(s, store, &mut pool, e);
    }
    for j in jobs {
        pool.submit(j);
    }
    let end = Instant::now() + Duration::from_secs(90);
    let mut quiet = 0;
    while Instant::now() < end && quiet <= 20 {
        match pool.wait(Duration::from_millis(500)) {
            Some(e) => {
                quiet = 0;
                applied(s, store, &mut pool, e);
            }
            None => quiet += 1,
        }
    }
}

/// An event from the pool: said when it says something, applied to the session, and the jobs
/// that brings handed on (changes to mail kept for `sync`, as `run` keeps them).
fn applied(s: &mut Session, store: &Store, pool: &mut Pool, e: Event) {
    if let Some(p) = progress(&e) {
        errln!("{p}");
    }
    s.apply(e);
    for j in s.take_jobs() {
        if matches!(j, Job::Apply { .. }) {
            if let Err(e) = keep_changes(store, vec![j]) {
                errln!("a change couldn't be kept: {e}");
            }
        } else {
            pool.submit(j);
        }
    }
}

/// Changes to mail (moves, flags, deletions, folders) kept as the app keeps them: made in the
/// cache and queued for the server, which the next `sync` sends (they were dropped before).
/// How many were kept, and how many other jobs (sending, fetching) were left to the app.
fn keep_changes(store: &Store, jobs: Vec<Job>) -> Result<(usize, Vec<Job>), String> {
    let mut queued = 0;
    let mut other = Vec::new();
    for job in jobs {
        match job {
            Job::Apply { account, op } => {
                store.apply_op(&account, &op).map_err(|e| e.to_string())?;
                store.add_op(&account, op).map_err(|e| e.to_string())?;
                queued += 1;
            }
            j => other.push(j),
        }
    }
    Ok((queued, other))
}

/// A minimal logger: `RUST_LOG=debug` (or `info`, `quatrelle_net=debug`, …) shows the workers'
/// log lines on stderr. Without it, warnings and errors only: a command's own output stays
/// what it was.
struct CliLogger;

impl log::Log for CliLogger {
    fn enabled(&self, m: &log::Metadata) -> bool {
        let want = std::env::var("RUST_LOG").unwrap_or_default();
        if want.is_empty() {
            return m.level() <= log::Level::Warn;
        }
        for part in want.split(',') {
            let (target, level) = match part.split_once('=') {
                Some((t, l)) => (t.trim(), l.trim().to_ascii_lowercase()),
                None => ("", part.trim().to_ascii_lowercase()),
            };
            let max = match level.as_str() {
                "error" => log::LevelFilter::Error,
                "warn" => log::LevelFilter::Warn,
                "info" => log::LevelFilter::Info,
                "debug" => log::LevelFilter::Debug,
                "trace" => log::LevelFilter::Trace,
                "off" => log::LevelFilter::Off,
                _ => continue,
            };
            if (target.is_empty() || m.target().starts_with(target)) && m.level() <= max {
                return true;
            }
        }
        false
    }
    fn log(&self, r: &log::Record) {
        if self.enabled(r.metadata()) {
            errln!("[{}] {}: {}", r.level(), r.target(), r.args());
        }
    }
    fn flush(&self) {}
}

fn main() -> ExitCode {
    static LOGGER: CliLogger = CliLogger;
    let _ = log::set_logger(&LOGGER);
    log::set_max_level(log::LevelFilter::Trace);
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            errln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

/// What a command that waits on the network says about an event, on stderr.
fn progress(e: &Event) -> Option<String> {
    Some(match e {
        Event::Status { status, .. } => match status {
            SyncStatus::Connecting => "connecting…".to_string(),
            SyncStatus::Syncing { folder } => format!("updating {}…", quatrelle_engine::model::utf7::decode(folder)),
            SyncStatus::Online { .. } => "up to date".to_string(),
            SyncStatus::NeedsPassword { error } => format!("sign-in failed: {error}"),
            SyncStatus::NeedsTrust { site } => format!("{site} isn't allowed for this account"),
            SyncStatus::Error { error } => format!("error: {error}"),
            SyncStatus::Offline => return None,
        },
        // A calendar's discovery stopped at another site: the mail goes on, and nothing else says it.
        Event::TrustAsked { site, .. } => format!("{site} isn't allowed for this account"),
        Event::Notice { message, .. } => format!("note: {message}"),
        Event::OpFailed { error, .. } => format!("change refused: {error}"),
        Event::DavSynced { account, sync } => {
            if sync.errors.is_empty() && sync.pushed_events.is_empty() && sync.pushed_cards.is_empty() {
                return None;
            }
            let mut s = format!("dav {account}: {} pushed", sync.pushed_events.len() + sync.pushed_cards.len() + sync.pushed_notes.len());
            for e in &sync.errors {
                s.push_str(&format!("; error: {e}"));
            }
            s
        }
        _ => return None,
    })
}

/// A sender warning (`message.read`'s `warning`) said in a line.
fn sender_warning_text(w: &Value) -> String {
    let f = |k: &str| w[k].as_str().unwrap_or("").to_string();
    match w["kind"].as_str().unwrap_or("") {
        "lookalike" => format!("this comes from {}, which looks like {} but isn't it.", f("domain"), f("like")),
        "nameShowsOther" => format!("the sender's name shows {}, but this comes from {}.", f("shown"), f("real")),
        "nameOfKnownPerson" => format!("you know {} as {}, but this comes from {}.", f("name"), f("known"), f("real")),
        "signatureShowsOther" => format!("the signature gives {}, but this comes from {}.", f("shown"), f("real")),
        other => format!("the sender doesn't add up ({}).", other.chars().take(40).collect::<String>()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quatrelle_engine::model::job::Op;
    use quatrelle_engine::model::{Flag, MessageKey};

    /// What's printed can't drive the terminal: an escape (colours, the window's title, clearing
    /// the screen), a bell, a lone carriage return (which rewrote the start of a From line) and
    /// C1's one-byte escape are shown as escapes; text, line ends (CRLF too) and tabs as they are.
    #[test]
    fn printed_text_cant_drive_the_terminal() {
        assert_eq!(printable("Re: Quarterly figures, 2026 \u{2014} Zoë"), "Re: Quarterly figures, 2026 \u{2014} Zoë");
        assert_eq!(printable("one\ntwo\r\nthree\tfour"), "one\ntwo\r\nthree\tfour");
        assert_eq!(printable("\u{1b}]0;pwned\u{7}\u{1b}[31mred"), "\\u{1b}]0;pwned\\u{7}\\u{1b}[31mred");
        assert_eq!(printable("Riley\rSpoofed"), "Riley\\rSpoofed");
        assert_eq!(printable("a\u{9b}2Jb\u{7f}c\0d"), "a\\u{9b}2Jb\\u{7f}c\\u{0}d");
        assert_eq!(printable("ends with\r"), "ends with\\r");
    }

    /// A calendar's discovery stopped at another site says so, as a connection stopped there does.
    #[test]
    fn a_site_to_allow_is_said_however_it_comes() {
        let status = Event::Status { account: "a1".into(), status: SyncStatus::NeedsTrust { site: "icloud.com".into() } };
        let asked = Event::TrustAsked { account: "a1".into(), site: "icloud.com".into() };
        assert_eq!(progress(&status).as_deref(), Some("icloud.com isn't allowed for this account"));
        assert_eq!(progress(&asked), progress(&status));
    }

    /// Each sender warning `message.read` gives is said in a line, one not known yet too.
    #[test]
    fn sender_warnings_are_said() {
        let w = json!({"kind": "nameOfKnownPerson", "name": "Ana Exemple", "known": "ana@corp.example", "real": "ana.exemple.fictive@gmail.com"});
        assert_eq!(sender_warning_text(&w), "you know Ana Exemple as ana@corp.example, but this comes from ana.exemple.fictive@gmail.com.");
        let w = json!({"kind": "signatureShowsOther", "shown": "corp.example", "real": "ana.exemple.fictive@gmail.com"});
        assert_eq!(sender_warning_text(&w), "the signature gives corp.example, but this comes from ana.exemple.fictive@gmail.com.");
        assert_eq!(sender_warning_text(&json!({"kind": 5})), "the sender doesn't add up ().");
    }

    /// A change made with `run` waits for `sync` instead of being dropped.
    #[test]
    fn changes_made_with_run_are_kept_for_sync() {
        let dir = std::env::temp_dir().join(format!("quatrelle-cli-keep-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let store = Store::open(&dir).unwrap();
        let key = MessageKey { account: "a1".into(), folder: "INBOX".into(), validity: 1, uid: 7 };
        let op = Op::SetFlag { keys: vec![key], flag: Flag::Flagged, on: true, all: false };
        let jobs = vec![Job::Apply { account: "a1".into(), op: op.clone() }, Job::SyncAll { account: "a1".into() }];
        assert_eq!(keep_changes(&store, jobs).unwrap(), (1, vec![Job::SyncAll { account: "a1".into() }]));
        assert_eq!(store.load_ops("a1").unwrap(), vec![op]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
