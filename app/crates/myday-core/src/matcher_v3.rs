//! Matcher v3: the master model. Labeling only (merging and blocks are untouched).
//!
//! Per window three questions in order: what is it (activity class), Work or Life, and for whom
//! (project, only for work). Every rung that spoke is kept in the label's `trace`.
//!
//! Category ladder, first rung that answers decides:
//!  1 your edit, 2 your narrow rules, 3 your exact-window fix, 4 Firm class, 5 Lean class (tipped to
//!  Work by a project word, repo or your rule naming a project), 6 your broad rules, 7 classifier,
//!  8 stored local AI label, 9 unsure.
//! Project ladder (work only):
//!  1 your edit, 2 narrow rule naming a project, 3 exact-window fix, 4 repo, 5 dedicated account,
//!  6 project words, 7 Claude thread / picker / neighbours, 8 classifier or AI, 9 broad rules,
//!  10 mixed account hint, Never the default project.
//!
//! The repo is the deepest git repo of the Claude Code session folder, an editor or terminal
//! window's folder, or the folder of the process serving a localhost, 127.0.0.1 or [::1] port. A
//! repo is mapped to a project by a folder rule on exactly that repo, else by its folder name
//! matching a project name or alias. A mapped repo is sure and wins outright (your edits, narrow
//! rules and exact-window fixes are the manual override above it). A folder rule on a folder that
//! holds several repos is a broad default and never beats a repo. A repo no project names, under
//! such a folder rule, takes that folder's project (sure) at the same repo rung, just after a mapped repo. A git worktree is its main repo. An
//! unmapped repo with no folder rule is work, goes to the catch-all, and Quick check asks once per
//! repo. Claude desktop projects can be linked to a repo by a Quick check answer (`claude_links`).
//!
//! Two confidences, and Unsorted (Ayadi, Dec 6 2026). Every label carries how sure the category
//! is and, apart from it, how sure the project is (`Label::split`); `Label::confidence` is the
//! category's. An unsure project never makes Work unsure. A category under the one 60% line
//! (`Label::ASK`) becomes Unsorted: it counts in no other category, keeps the category it leaned
//! to for Quick check, and Quick check asks about it. Quick check also asks about a Work label
//! whose project is under the line. An unreadable Claude window amid Claude windows naming a
//! project, and a Supporting window in a dedicated account, are Work fairly sure.
//!
//! Guardrails: titles, apps, sites, folders and accounts only. Screen text (OCR, Mac only) arrives
//! through `Window::screen_text`; it is read for project words only in Email, Work chat, Asking AI,
//! Making, Managing and Building windows, never tips a window to Work, never decides a project in a
//! mixed account unless the work around it agrees, and never appears in a trace.
//!
//! Messenger is people chat: personal chats and calls (Messenger, WhatsApp, FaceTime, Messages,
//! Signal, Telegram) are stored as Life, `play`, with no project. People is an overlay in the model
//! (not a stored category): the day adds it on top of every chat and call window of 30 s or more
//! (`Catalog::chat`, `Catalog::people`), whatever the window's own category, so a chat you relabel
//! to Work, or a rule that makes WhatsApp Work, moves its time to Work and keeps it in People.
//! v3 only has to store `play`. Work chat (Slack, Teams, work Discord) is unchanged.
//!
//! Cost: everything that depends only on the rules, projects and catalog (rule scopes, word indexes,
//! life words) is built once in `EngineV3::new`. Per window the class, rule hits and evidence are
//! computed once; neighbours are found by binary search over the time-sorted windows.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::catalog::Entry;
use crate::label::{is_claude, is_local, is_unread_claude, words, Engine, PREVIEW_HOSTS};
use crate::model::{cat, folder_name, Label, Override, Source, Sureness, TraceStep, Window};
use crate::rules::{Conditions, Facts, Rule};

/// Confidences and thresholds, mirroring spec section 5.
pub mod conf {
    pub const EDIT: f64 = 1.0;
    pub const EXACT_FIX: f64 = 0.97;
    pub const NARROW_RULE: f64 = 0.95;
    pub const FIRM_CLASS: f64 = 0.9;
    pub const BROAD_RULE: f64 = 0.7;
    pub const LEAN: f64 = 0.7;
    /// A Lean class with a project word, repo or rule, or with a dedicated account behind it.
    pub const LEAN_WITH_EVIDENCE: f64 = 0.8;
    pub const LEAN_WITH_EVIDENCE_AND_ACCOUNT: f64 = 0.85;
    pub const DEDICATED_ACCOUNT_OPEN: f64 = 0.8;
    pub const CLASSIFIER_CAP: f64 = 0.85;
    pub const AI_CAP: f64 = 0.75;
    pub const UNSURE: f64 = 0.4;
    /// The catch-all project is at most fairly sure by itself.
    pub const WEAK_MAX: f64 = 0.75;
    /// A category only the classifier or the local AI guessed stays below fairly sure.
    pub const WEAK_MAX_GUESS: f64 = 0.55;
    pub const NO_PROJECT: f64 = 0.55;
    pub const REPO: f64 = 0.9;
    /// A repo no project names, under a folder rule that covers it: sure, just below a named repo.
    pub const REPO_FOLDER_RULE: f64 = 0.8;
    /// Work with no project signal goes to the catch-all project, at the lowest confidence.
    pub const CATCH_ALL: f64 = 0.3;
    pub const WORDS: f64 = 0.85;
    pub const SCREEN_WORDS: f64 = 0.65;
    /// Dev or deploy words in the title: Work, no project.
    pub const WORK_WORDS: f64 = 0.75;
    pub const CLAUDE_PROJECT: f64 = 0.85;
    pub const DEDICATED_ACCOUNT: f64 = 0.85;
    pub const NEIGHBOURS_CAP: f64 = 0.85;
    pub const NEIGHBOUR_DOMINANT: f64 = 0.6;
    pub const CLASSIFIER_PROJECT_CAP: f64 = 0.8;
    /// The classifier's project needs this much when the window is already work by its class, more when its category is itself a guess.
    pub const CLASSIFIER_PROJECT_MIN: f64 = 0.35;
    pub const CLASSIFIER_PROJECT_MIN_GUESSED: f64 = 0.5;
    pub const AI_PROJECT: f64 = 0.6;
    pub const BROAD_PROJECT: f64 = 0.65;
    pub const MIXED_HINT: f64 = 0.45;
    pub const CONFLICT_WORDS_WIN: f64 = 0.7;
    pub const CONFLICT_ACCOUNT_WINS: f64 = 0.5;
    /// Screen words (OCR) against a dedicated account: the account keeps the project and the
    /// window stays sure (at most this confidence, never below the sure threshold on its own).
    pub const CONFLICT_SCREEN_WORDS: f64 = crate::model::Label::SURE;
    pub const INHERIT_BOTH_SIDES: f64 = 0.75;
    pub const INHERIT_ONE_SIDE: f64 = 0.7;
    /// Each independent agreeing rung adds this, up to `AGREE_MAX`.
    pub const AGREE_STEP: f64 = 0.04;
    pub const AGREE_MAX: f64 = 0.97;
    /// A strong disagreeing rung below the decider caps the label here.
    pub const DISAGREE_CAP: f64 = 0.75;
    pub const STRONG: f64 = 0.85;
    /// A project hint tips a class this much below how sure the hint is.
    pub const TIP_DISCOUNT: f64 = 0.05;
    pub const TIP_MAX: f64 = 0.9;
    /// The window of time around a window whose work counts as "around it" (ms).
    pub const NEAR_MS: i64 = 30 * 60_000;
    /// Around a window, a project must hold this much of the evidence-bearing time (ms, share).
    pub const NEARBY_MIN_MS: i64 = 3 * 60_000;
    pub const NEARBY_SHARE: f64 = 0.6;
    /// Neighbour windows handed to the old Claude and preview logic (ms either side).
    pub const NEIGHBOUR_SCOPE_MS: i64 = 2 * 3_600_000;
}

use conf::NEAR_MS as NEAR;

// ---------------------------------------------------------------------------------------------
// Classes

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Class {
    Building,
    Making,
    AskingAi,
    Email,
    Managing,
    WorkChat,
    Calls,
    Messaging,
    Watching,
    Streaming,
    Scrolling,
    Reading,
    Listening,
    Shopping,
    Gaming,
    Fitness,
    Learning,
    Admin,
    /// A professional network (LinkedIn): always Work; the project comes from a rule of yours
    /// or the account, else the catch-all.
    Networking,
    Supporting,
    Open,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Firmness {
    /// Only your edit or rule changes it.
    Firm,
    /// A project word, repo or your rule naming a project can tip it to Work.
    Lean,
    /// Anything may decide, else unsure.
    Open,
    /// Takes the label of the work around it.
    Inherit,
}

impl Class {
    pub fn name(self) -> String {
        serde_json::to_value(self)
            .ok()
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_default()
    }

    pub fn firmness(self) -> Firmness {
        use Class::*;
        match self {
            Building | Calls | Streaming | Shopping | Gaming | Fitness | Admin | Networking => {
                Firmness::Firm
            }
            Making | Managing | WorkChat | Messaging | Watching | Scrolling | Reading
            | Listening | Learning => Firmness::Lean,
            AskingAi | Email | Open => Firmness::Open,
            Supporting => Firmness::Inherit,
        }
    }

    /// The category a Firm or Lean class stands for. Learning has no built-in category yet, so it
    /// is stored as play; Admin is stored as other.
    pub fn category(self) -> Option<&'static str> {
        use Class::*;
        match self {
            Building | Making | Managing | WorkChat | Calls | Networking => Some(cat::WORK),
            // Personal chat apps (WhatsApp, Messenger, Telegram, Signal, Discord) are Play; People
            // rides on top of them as an overlay (`Catalog::chat`), it is never the stored category.
            Messaging | Watching | Streaming | Scrolling | Reading | Listening | Shopping
            | Gaming | Fitness | Learning => Some(cat::PLAY),
            Admin => Some(cat::OTHER),
            AskingAi | Email | Supporting | Open => None,
        }
    }

    /// What a class is called where you can change its default (Settings > Rules).
    pub fn group_name(self) -> &'static str {
        use Class::*;
        match self {
            Building => "coding and building",
            Making => "design and making",
            AskingAi => "AI chats",
            Email => "email",
            Managing => "planning and docs",
            WorkChat => "work chat",
            Calls => "calls",
            Messaging => "messaging",
            Watching => "video",
            Streaming => "films and series",
            Scrolling => "social feeds",
            Reading => "reading and news",
            Listening => "music and podcasts",
            Shopping => "shopping",
            Gaming => "games",
            Fitness => "fitness",
            Learning => "learning",
            Admin => "banking and admin",
            Networking => "professional networks",
            Supporting => "utilities",
            Open => "browsers",
        }
    }

    /// The classes whose default you can change, in the order Settings shows them. Open and
    /// Supporting have no default of their own (they take it from around them).
    pub const CHANGEABLE: [Class; 19] = [
        Class::Scrolling,
        Class::Watching,
        Class::Streaming,
        Class::Listening,
        Class::Gaming,
        Class::Reading,
        Class::Shopping,
        Class::Messaging,
        Class::Learning,
        Class::Fitness,
        Class::Admin,
        Class::AskingAi,
        Class::Email,
        Class::WorkChat,
        Class::Calls,
        Class::Networking,
        Class::Making,
        Class::Managing,
        Class::Building,
    ];

    /// Classes that run behind the foreground work (music, a call, a stream): a Supporting window
    /// never takes its label from them.
    pub fn is_background(self) -> bool {
        matches!(self, Class::Listening | Class::Calls | Class::Streaming)
    }

    /// Whether screen text may be read for project words in windows of this class.
    fn reads_screen_text(self) -> bool {
        matches!(
            self,
            Class::Email
                | Class::WorkChat
                | Class::AskingAi
                | Class::Making
                | Class::Managing
                | Class::Building
        )
    }
}

/// Sites and apps with no catalog entry yet, by a lowercase fragment of the domain, app name or bundle id.
const EXTRA_CLASSES: &[(&str, Class)] = &[
    ("intervals.icu", Class::Fitness),
    ("garmin connect", Class::Fitness),
    ("connect.garmin.com", Class::Fitness),
    ("trainingpeaks", Class::Fitness),
];

/// Chat apps that also run in a browser: (domain, path prefix a window must be on when the path
/// is known, title words that say a domain-wide site is on its chat part, app name, desktop
/// bundle id). Windows carry only the domain, not the URL path, so a site that is not only chat
/// (instagram.com, facebook.com) needs one of the title words; a chat-only site needs none.
/// Whatever the desktop app is labelled (including by your own rule on it), the web one gets.
const WEB_CHATS: &[(&str, &str, &[&str], &str, &str)] = &[
    ("messenger.com", "", &[], "Messenger", "com.facebook.archon"),
    ("web.whatsapp.com", "", &[], "WhatsApp", "net.whatsapp.WhatsApp"),
    ("web.telegram.org", "", &[], "Telegram", "ru.keepcoder.Telegram"),
    ("discord.com", "/channels", &[], "Discord", "com.hnc.Discord"),
    (
        "instagram.com",
        "/direct/",
        &["chats", "direct", "inbox"],
        "Messenger",
        "com.facebook.archon",
    ),
    (
        "facebook.com",
        "/messages/",
        &["messenger"],
        "Messenger",
        "com.facebook.archon",
    ),
];

/// A browser window on the web version of a chat app: (app name, desktop bundle id). `path` is the
/// URL path when the caller has it; the window record does not, so then the title decides.
pub fn web_chat(
    domain: &str,
    path: Option<&str>,
    title: &str,
) -> Option<(&'static str, &'static str)> {
    let host = domain.to_lowercase();
    let host = host.split(':').next().unwrap_or("");
    let host = host.trim_start_matches("www.");
    WEB_CHATS
        .iter()
        .find(|(d, ..)| host == *d || host.ends_with(&format!(".{d}")))
        .filter(|(_, prefix, hints, ..)| match path {
            Some(p) => p.to_lowercase().starts_with(prefix),
            None => {
                hints.is_empty() || {
                    let t = words(title);
                    t.split(' ').any(|x| hints.contains(&x))
                }
            }
        })
        .map(|(_, _, _, app, bundle)| (*app, *bundle))
}

/// Words in a chat title or subject that say the topic is life, not work. Ambiguous words (ftp,
/// game, tax, flight, checkout) are left out, and a project word in the same title always wins.
const LIFE_WORDS: &[(&[&str], Class)] = &[
    (
        &[
            "marathon",
            "workout",
            "vo2",
            "cycling",
            "swimming",
            "gym",
            "strava",
            "triathlon",
            "heart rate",
            "training plan",
            "half marathon",
            "calories",
        ],
        Class::Fitness,
    ),
    (
        &[
            "passport",
            "visa application",
            "insurance",
            "mortgage",
            "doctor",
            "dentist",
            "hotel",
        ],
        Class::Admin,
    ),
    (&["recipe", "recipes", "movie", "gaming"], Class::Reading),
    // Shopping and home: what to buy, for the house. Stored as play (Life).
    (
        &[
            "fridge",
            "refrigerator",
            "freezer",
            "appliance",
            "appliances",
            "dishwasher",
            "washing machine",
            "radio",
            "discount",
            "coupon",
            "furniture",
            "mattress",
            "sofa",
            "buy",
            "buying",
            "purchase",
            "shopping",
        ],
        Class::Shopping,
    ),
    // Health: stored as play (Life), like fitness.
    (
        &[
            "symptoms",
            "medication",
            "vitamin",
            "vitamins",
            "supplement",
            "supplements",
            "nutrition",
            "diet",
            "migraine",
            "sleep",
        ],
        Class::Fitness,
    ),
];
/// A title with one of these is about tech or work even beside a buying word ("home server
/// purchase research"), so it is not read as life.
const WORK_VETO_WORDS: &[&str] = &[
    "server",
    "servers",
    "api",
    "sdk",
    "code",
    "database",
    "cloud",
    "saas",
    "license",
    "hosting",
    "domain",
    "software",
    "subscription",
    "deploy",
    "bug",
    "error",
    "build",
    "fix",
    "fixing",
    "fixes",
    "showing",
    "import",
    "importing",
    "sync",
    "app",
    "apps",
    "test",
    "tests",
    "testing",
    "feature",
    "refactor",
    "script",
    "crash",
    "issue",
    "debug",
    "implement",
    "repo",
    "git",
    "github",
    "commit",
    "ui",
    "dashboard",
    "parser",
    "pipeline",
    "schema",
    "migration",
];
/// Words that say a window is dev or deploy work whoever it is for.
const WORK_TOPIC_WORDS: &[&str] = &[
    "deploy",
    "deploys",
    "deployed",
    "deployment",
    "vercel",
    "netlify",
];
const CART_WORDS: &[&str] = &["cart", "checkout", "panier", "basket"];
const NEW_TAB_TITLES: &[&str] = &["new tab", "about:blank", "start page", "nouvel onglet"];

// ---------------------------------------------------------------------------------------------
// Accounts

/// An account (a Chrome profile, a Slack workspace, a Claude account) and whether it is dedicated
/// to one project. An account not in the table counts as mixed until you say otherwise.
#[derive(Debug, Clone, PartialEq)]
pub struct Account {
    /// Bundle id of the app that carries it (a Chrome web app under it matches too).
    pub bundle_id: String,
    /// Lowercase account name, or a fragment of it.
    pub pattern: String,
    /// The pattern must equal the whole account name.
    pub exact: bool,
    /// The project it is dedicated to; None for a mixed account.
    pub dedicated: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Accounts {
    pub list: Vec<Account>,
}

pub const CHROME: &str = "com.google.Chrome";
pub const SLACK: &str = "com.tinyspeck.slackmacgap";
pub const CLAUDE: &str = "com.anthropic.claudefordesktop";
pub const NOTION: &str = "notion.id";

impl Accounts {
    /// The row a window's account belongs to: an exact name first, then a dedicated row, then the
    /// longest matching fragment.
    pub fn find(&self, w: &Window) -> Option<&Account> {
        let name = w.account.as_deref()?.to_lowercase();
        self.list
            .iter()
            .filter(|a| {
                !a.pattern.is_empty()
                    && (a.bundle_id == w.bundle_id
                        || w.bundle_id.starts_with(&format!("{}.app.", a.bundle_id)))
            })
            .filter(|a| {
                if a.exact {
                    name == a.pattern
                } else {
                    name.contains(&a.pattern)
                }
            })
            .max_by_key(|a| (a.exact, a.dedicated.is_some(), a.pattern.len()))
    }
}

/// Rewrites account conditions that hold an account id (Claude stores the UUID in its rules, while
/// windows carry the name) to the name, for the ids given. Stored rows stay as they are.
pub fn with_account_names(
    mut rules: crate::rules::RuleSet,
    names: &HashMap<String, String>,
) -> crate::rules::RuleSet {
    for r in rules.rules.iter_mut() {
        if let Some(a) = r.when.account.as_mut() {
            if let Some(n) = names.get(a.as_str()) {
                *a = n.clone();
            }
        }
    }
    rules
}

/// Built-in aliases: none. Other words that name a project are each person's own (the
/// `project_aliases` setting), like which account serves which project (the `accounts` table):
/// nothing about one person's clients ships in the app.
pub fn default_aliases() -> HashMap<String, Vec<String>> {
    HashMap::new()
}

/// Words too generic to name a project.
fn generic(w: &str) -> bool {
    matches!(
        w,
        "personal"
            | "work"
            | "home"
            | "test"
            | "tests"
            | "docs"
            | "app"
            | "apps"
            | "general"
            | "notes"
            | "main"
            | "project"
            | "projects"
            | "design"
            | "team"
            | "inbox"
            | "meeting"
            | "code"
            | "site"
            | "website"
            | "claude"
            | "slack"
            | "chrome"
            | "thread"
            | "new"
            | "tab"
            | "untitled"
            | "default"
    )
}

// ---------------------------------------------------------------------------------------------
// Rungs and opinions

/// A rung of the ladders; its text is what the trace shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rung {
    Class,
    Edit,
    NarrowRule,
    ExactFix,
    FirmClass,
    LeanClass,
    LeanTipped,
    ProjectEvidence,
    DedicatedAccount,
    BroadRule,
    Classifier,
    LocalAi,
    Unsure,
    Supporting,
    Inherit,
    Repo,
    Words,
    ScreenWords,
    ClaudeProject,
    Neighbours,
    MixedHint,
    Conflict,
    CatchAll,
    Unsorted,
}

impl Rung {
    pub fn as_str(self) -> &'static str {
        match self {
            Rung::Class => "class",
            Rung::Edit => "edit",
            Rung::NarrowRule => "narrow rule",
            Rung::ExactFix => "exact-window fix",
            Rung::FirmClass => "firm class",
            Rung::LeanClass => "lean class",
            Rung::LeanTipped => "lean class tipped to work",
            Rung::ProjectEvidence => "project evidence",
            Rung::DedicatedAccount => "dedicated account",
            Rung::BroadRule => "broad rule",
            Rung::Classifier => "classifier",
            Rung::LocalAi => "local AI",
            Rung::Unsure => "unsure",
            Rung::Supporting => "supporting",
            Rung::Inherit => "inherit",
            Rung::Repo => "repo",
            Rung::Words => "words",
            Rung::ScreenWords => "screen words",
            Rung::ClaudeProject => "claude project",
            Rung::Neighbours => "neighbours",
            Rung::MixedHint => "mixed account hint",
            Rung::Conflict => "conflict",
            Rung::CatchAll => "catch-all",
            Rung::Unsorted => "unsorted",
        }
    }
}

/// What one rung says: a category (category ladder) or a project (project ladder).
#[derive(Debug, Clone)]
struct Opinion {
    rung: Rung,
    verdict: String,
    conf: f64,
    source: Source,
    evidence: String,
    /// Opinions fed by the same evidence share a key and count as one when they agree.
    key: &'static str,
}

/// Why a label says it cannot tell.
const CANT_TELL: &str = "Can't tell: nothing in the title, app, site or account says what this is";

fn trace_step(rung: &str, verdict: &str, evidence: &str) -> TraceStep {
    TraceStep {
        rung: rung.into(),
        verdict: verdict.into(),
        evidence: evidence.into(),
    }
}

/// What the window itself says about its project, whatever its account says.
#[derive(Debug, Clone, Default)]
struct Evidence {
    /// A repo mapped to a project: sure, wins the project ladder after your own overrides.
    repo: Option<Opinion>,
    /// The repo folder when it is a git repo no project names and no folder rule covers.
    unknown_repo: Option<String>,
    /// A repo no project names, covered by a broad folder rule: that folder's project (sure).
    repo_folder: Option<Opinion>,
    title_words: Option<Opinion>,
    screen_words: Option<Opinion>,
    claude: Option<Opinion>,
    /// Deploy words (deploy, Vercel, Netlify): Work, but they say nothing about whose.
    work_words: Option<Opinion>,
}

impl Evidence {
    fn own_project(&self) -> Option<&str> {
        self.repo
            .as_ref()
            .or(self.title_words.as_ref())
            .or(self.claude.as_ref())
            .map(|o| o.verdict.as_str())
    }
}

// ---------------------------------------------------------------------------------------------
// Compiled rules

#[derive(Debug, Clone, Copy, PartialEq)]
enum Scope {
    Narrow,
    Broad,
    Account,
}

/// A rule with everything that does not depend on the window worked out once.
struct CompiledRule {
    rule: Rule,
    /// Position in the rule list, which is newest first: the tie-break "ties newest".
    idx: usize,
    specificity: u32,
    base: Scope,
    /// A site-only or app-only rule: when it only restates a Lean class it is a default, not a narrow word.
    restatable: bool,
    /// A rule on a repo path (with or without the app) and nothing else.
    folder_only: bool,
}

#[derive(Clone, Copy)]
struct Hit {
    rule: usize,
    scope: Scope,
}

/// Everything that depends on the window alone, worked out once.
struct Prepared {
    class: Class,
    class_why: String,
    /// The class came from a site named in the title, not from an address, or from the category
    /// an app on no list declares for itself: a firm class is then only fairly sure
    /// (`conf::LEAN`), never sure.
    title_site: bool,
    hits: Vec<Hit>,
    evidence: Evidence,
    /// The narrow rule naming a work project (not a repo path rule), as (project, label).
    narrow_project: Option<(String, String)>,
}

/// The windows the engine works over, sorted by start, with what each says on its own.
pub struct Context<'a> {
    windows: &'a [Window],
    order: Vec<usize>,
    position: Vec<usize>,
    prepared: Vec<Prepared>,
    max_ms: i64,
}

/// Your edits, indexed: an edit with exactly a window's span is bound to that window; a longer
/// edit covers the windows whose midpoint it holds. The newest edit wins.
struct EditIndex<'a> {
    exact: HashMap<(i64, i64), &'a Override>,
    spans: Vec<(usize, &'a Override)>,
    max_len: i64,
}

impl<'a> EditIndex<'a> {
    fn new(edits: &'a [Override]) -> Self {
        let mut exact = HashMap::new();
        let mut spans: Vec<(usize, &Override)> = Vec::new();
        for (i, o) in edits
            .iter()
            .enumerate()
            .filter(|(_, o)| o.kind == "relabel")
        {
            exact.insert((o.start, o.end), o);
            spans.push((i, o));
        }
        spans.sort_by_key(|(_, o)| o.start);
        let max_len = spans
            .iter()
            .map(|(_, o)| o.end - o.start)
            .max()
            .unwrap_or(0);
        EditIndex {
            exact,
            spans,
            max_len,
        }
    }

    fn of(&self, w: &Window) -> Option<&'a Override> {
        if let Some(o) = self.exact.get(&(w.start, w.end)) {
            return Some(o);
        }
        let mid = w.start + (w.end - w.start) / 2;
        let hi = self.spans.partition_point(|(_, o)| o.start <= mid);
        self.spans[..hi]
            .iter()
            .rev()
            .take_while(|(_, o)| o.start >= mid - self.max_len)
            .filter(|(_, o)| o.end > mid)
            .max_by_key(|(i, _)| *i)
            .map(|(_, o)| *o)
    }
}

/// Project names, aliases and folder names as whole-word phrases, matched against a text's words.
struct WordIndex {
    phrases: HashMap<String, Vec<usize>>,
    max_words: usize,
    projects: Vec<String>,
}

impl WordIndex {
    fn build(
        names: &[String],
        aliases: &HashMap<String, Vec<String>>,
        folders: &[(String, String)],
        default_project: Option<&str>,
    ) -> WordIndex {
        let mut projects: Vec<String> = Vec::new();
        let mut phrases: HashMap<String, Vec<usize>> = HashMap::new();
        let mut max_words = 1;
        let mut add = |phrase: String, project: &str| {
            if phrase.chars().count() < 4 || generic(&phrase) {
                return;
            }
            let at = projects
                .iter()
                .position(|p| p == project)
                .unwrap_or_else(|| {
                    projects.push(project.to_string());
                    projects.len() - 1
                });
            max_words = max_words.max(phrase.split(' ').count());
            let e = phrases.entry(phrase).or_default();
            if !e.contains(&at) {
                e.push(at);
            }
        };
        for p in names.iter().filter(|p| Some(p.as_str()) != default_project) {
            let w = words(p);
            add(w.clone(), p);
            // Run together too, the way a domain writes it: "My Day" is also "myday".
            add(w.replace(' ', ""), p);
            if let Some(first) = w.split(' ').next() {
                add(first.to_string(), p);
            }
            for a in aliases.get(p).into_iter().flatten() {
                let a = words(a);
                add(a.replace(' ', ""), p);
                add(a, p);
            }
        }
        for (folder, p) in folders
            .iter()
            .filter(|(_, p)| Some(p.as_str()) != default_project)
        {
            add(words(folder_name(folder)), p);
        }
        WordIndex {
            phrases,
            max_words,
            projects,
        }
    }

    /// The one project a text names; two projects named means none.
    fn find(&self, text: &str) -> Option<&str> {
        self.find_ignoring(text, &HashSet::new())
    }

    /// Like `find`, but a phrase made only of `ignore` words does not count: text that merely
    /// repeats the active account's own name or org is not evidence.
    fn find_ignoring(&self, text: &str, ignore: &HashSet<String>) -> Option<&str> {
        let w = words(text);
        let ws: Vec<&str> = w.split(' ').filter(|s| !s.is_empty()).collect();
        let mut found: Vec<usize> = Vec::new();
        for i in 0..ws.len() {
            for n in 1..=self.max_words.min(ws.len() - i) {
                if !ignore.is_empty() && ws[i..i + n].iter().all(|t| ignore.contains(*t)) {
                    continue;
                }
                if let Some(ps) = self.phrases.get(&ws[i..i + n].join(" ")) {
                    for p in ps {
                        if !found.contains(p) {
                            found.push(*p);
                        }
                    }
                }
            }
        }
        (found.len() == 1).then(|| self.projects[found[0]].as_str())
    }
}

/// Marketing words products put in front of their name in a domain: try<name>.com, get<name>.app.
const DOMAIN_PREFIXES: [&str; 6] = ["try", "get", "use", "join", "hello", "go"];
/// And after it: <name>app.com, <name>hq.com.
const DOMAIN_SUFFIXES: [&str; 2] = ["app", "hq"];

/// A site's domain as words for the project index: its labels without "www" and the top-level
/// domain, split on hyphens, plus each label with a product prefix or suffix taken off, so
/// trymyday.com also reads "myday" and getfernhill.app "fernhill". What is left must be 4 letters or more;
/// the index then still needs a whole-word match on a project's name, alias or folder, so "today"
/// never reads as a project "Day" or "MyDay". Same strength as a project named in the title.
fn domain_words(domain: &str) -> String {
    let host = domain.rsplit_once(':').map_or(domain, |(h, p)| if p.chars().all(|c| c.is_ascii_digit()) { h } else { domain });
    let host = host.to_lowercase();
    let mut labels: Vec<&str> = host.split('.').filter(|l| !l.is_empty()).collect();
    if labels.first() == Some(&"www") {
        labels.remove(0);
    }
    if labels.len() > 1 {
        labels.pop();
        // A second-level country domain: example.co.uk, example.com.tn.
        if labels.len() > 1 && matches!(labels.last(), Some(&"co" | &"com" | &"org" | &"net" | &"ac" | &"gov")) {
            labels.pop();
        }
    }
    let mut out: Vec<String> = Vec::new();
    for part in labels.iter().flat_map(|l| l.split('-')).filter(|p| !p.is_empty()) {
        out.push(part.to_string());
        for pre in DOMAIN_PREFIXES {
            if let Some(rest) = part.strip_prefix(pre).filter(|r| r.chars().count() >= 4) {
                out.push(rest.to_string());
            }
        }
        for suf in DOMAIN_SUFFIXES {
            if let Some(rest) = part.strip_suffix(suf).filter(|r| r.chars().count() >= 4) {
                out.push(rest.to_string());
            }
        }
    }
    out.join(" ")
}

fn broad_folder(folder: &str, repo_roots: &[String]) -> bool {
    let f = folder.trim_end_matches('/');
    f.contains('/')
        && !repo_roots.iter().any(|r| r == f)
        && repo_roots.iter().any(|r| r.starts_with(&format!("{f}/")))
}

/// What an app not on MyDay's list says it is: the App Store category its developer gave it
/// (`LSApplicationCategoryType` on macOS, "Developer Tools", "Graphics & Design", "Games"). A new
/// coding tool (Orca, a week old) is on no list yet but calls itself a developer tool. Only
/// categories that say what the time is count; "Productivity", "Business", "Utilities" or
/// "Entertainment" hold work and life alike and say nothing. Helpers (`com.acme.app.helper`)
/// take their app's category. The app answers through `probe` (it reads the app's Info.plist),
/// once per bundle id; with no probe (tests, the phone) nothing is declared.
pub struct AppKinds {
    probe: Box<dyn Fn(&str) -> Option<String> + Send + Sync>,
    cache: Mutex<HashMap<String, Option<Class>>>,
}

impl Default for AppKinds {
    fn default() -> Self {
        AppKinds::with_probe(|_| None)
    }
}

impl AppKinds {
    /// `probe` gives the category an installed app declares (`public.app-category.developer-tools`).
    pub fn with_probe(probe: impl Fn(&str) -> Option<String> + Send + Sync + 'static) -> AppKinds {
        AppKinds { probe: Box::new(probe), cache: Mutex::new(HashMap::new()) }
    }

    /// The class an app's declared category stands for, if it says what the time is.
    pub fn class_of(&self, bundle_id: &str) -> Option<Class> {
        if bundle_id.trim().is_empty() {
            return None;
        }
        if let Some(hit) = self.cache.lock().unwrap_or_else(|e| e.into_inner()).get(bundle_id) {
            return *hit;
        }
        let found = crate::catalog::bundle_and_parents(bundle_id)
            .find_map(|b| (self.probe)(b))
            .and_then(|c| declared_class(&c));
        self.cache.lock().unwrap_or_else(|e| e.into_inner()).insert(bundle_id.to_string(), found);
        found
    }
}

/// The class of an App Store category, for the few that say what the time is.
pub fn declared_class(category: &str) -> Option<Class> {
    let c = category.trim().to_lowercase();
    let c = c.strip_prefix("public.app-category.").unwrap_or(&c);
    match c {
        "developer-tools" => Some(Class::Building),
        "graphics-design" => Some(Class::Making),
        "games" => Some(Class::Gaming),
        c if c.ends_with("-games") => Some(Class::Gaming),
        _ => None,
    }
}

/// The app's name for "why", else its bundle id.
fn app_label(w: &Window) -> &str {
    let n = w.app_name.trim();
    if n.is_empty() { &w.bundle_id } else { n }
}

/// How an app's declared category reads in "why": "Orca calls itself a developer tool".
fn declared_words(class: Class) -> &'static str {
    match class {
        Class::Building => "a developer tool",
        Class::Making => "a design app",
        Class::Gaming => "a game",
        _ => "this kind of app",
    }
}

/// Finds the deepest git repo holding a folder: walks up looking for `.git` (a directory or a
/// file), stopping at the first hit, never at or above the home folder. Answers are cached per
/// folder, so labeling many windows walks the disk once per distinct folder.
pub struct RepoFinder {
    home: String,
    probe: Box<dyn Fn(&str) -> bool + Send + Sync>,
    cache: Mutex<HashMap<String, Option<String>>>,
    probes: AtomicUsize,
    /// Read a `.git` file that points into another repo's `.git/worktrees` (real disk only).
    follow_gitdir: bool,
}

impl RepoFinder {
    /// Looks at the real disk. `home` is where the walk stops; folders outside it are not repos.
    pub fn on_disk(home: &str) -> RepoFinder {
        let mut f =
            RepoFinder::with_probe(home, |dir| std::path::Path::new(dir).join(".git").exists());
        f.follow_gitdir = true;
        f
    }

    /// A finder with its own test for "this folder has a `.git`".
    pub fn with_probe(
        home: &str,
        probe: impl Fn(&str) -> bool + Send + Sync + 'static,
    ) -> RepoFinder {
        RepoFinder {
            home: home.trim_end_matches('/').to_string(),
            probe: Box::new(probe),
            cache: Mutex::new(HashMap::new()),
            probes: AtomicUsize::new(0),
            follow_gitdir: false,
        }
    }

    /// The folder the walk stops at.
    pub fn home(&self) -> &str {
        &self.home
    }

    /// How many times the disk was asked (not counting cached answers).
    pub fn probes(&self) -> usize {
        self.probes.load(Ordering::Relaxed)
    }

    /// The deepest repo holding `folder`: a known root (cheap) or a folder with `.git`.
    pub fn find(&self, folder: &str, known: &[String]) -> Option<String> {
        let folder = folder.trim_end_matches('/');
        if let Some(hit) = self
            .cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(folder)
        {
            return hit.clone();
        }
        let found = self.walk(folder, known);
        self.cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(folder.to_string(), found.clone());
        found
    }

    /// A git worktree counts as its main repo: `<repo>/.claude/worktrees/x` by convention, or any
    /// worktree whose `.git` file names `<repo>/.git/worktrees/x`.
    fn main_repo(&self, dir: &str) -> String {
        if let Some((main, _)) = dir.split_once("/.claude/worktrees/") {
            return main.to_string();
        }
        if self.follow_gitdir {
            let file = std::path::Path::new(dir).join(".git");
            if file.is_file() {
                if let Some(main) = std::fs::read_to_string(&file)
                    .ok()
                    .and_then(|t| {
                        t.trim()
                            .strip_prefix("gitdir:")
                            .map(|g| g.trim().to_string())
                    })
                    .and_then(|g| g.split_once("/.git/worktrees/").map(|(m, _)| m.to_string()))
                {
                    return main;
                }
            }
        }
        dir.to_string()
    }

    fn walk(&self, folder: &str, known: &[String]) -> Option<String> {
        let mut dir = folder;
        loop {
            if known.iter().any(|k| k == dir) {
                return Some(dir.to_string());
            }
            let inside_home = !self.home.is_empty() && dir.starts_with(&format!("{}/", self.home));
            if inside_home {
                self.probes.fetch_add(1, Ordering::Relaxed);
                if (self.probe)(dir) {
                    return Some(self.main_repo(dir));
                }
            }
            match dir.rfind('/') {
                Some(0) | None => return None,
                Some(at) => dir = &dir[..at],
            }
        }
    }
}

pub struct EngineV3 {
    /// The old engine: its rules, catalog and classifier are shared.
    pub engine: Engine,
    pub accounts: Accounts,
    pub aliases: HashMap<String, Vec<String>>,
    /// Git repositories known on this Mac (the app finds them); a folder holding repos is broad.
    pub repo_roots: Vec<String>,
    /// Claude desktop project name (lowercase) to the repo folder you said it is.
    pub claude_links: HashMap<String, String>,
    /// Your own default for a whole class ("social feeds count as Work"), from Settings > Rules.
    /// It replaces the class's built-in category and is firm; your rules and fixes still win.
    pub class_defaults: HashMap<Class, String>,
    /// Finds the repo of a folder, cached per folder.
    pub repo_finder: RepoFinder,
    /// What apps not on the list say they are (their App Store category).
    pub app_kinds: AppKinds,
    compiled: Vec<CompiledRule>,
    words_index: WordIndex,
    /// Deepest first: (folder, project) of narrow work rules on a repo path.
    repo_folders: Vec<(String, String)>,
    /// Deepest first: (folder, project) of work rules on a folder that holds several repos.
    broad_folders: Vec<(String, String)>,
    life: HashMap<String, Class>,
    life_max_words: usize,
    default_project: Option<String>,
}

fn specificity(c: &Conditions) -> u32 {
    4 * c.title.is_some() as u32
        + 3 * c.domain.is_some() as u32
        + 3 * c.project.is_some() as u32
        + c.app.is_some() as u32
        + c.account.is_some() as u32
}

impl EngineV3 {
    /// `engine.rules.rules` must be newest first (the app builds them so): "ties newest" relies on it.
    pub fn new(engine: Engine, accounts: Accounts) -> EngineV3 {
        EngineV3::with_options(engine, accounts, default_aliases(), Vec::new())
    }

    pub fn with_options(
        mut engine: Engine,
        accounts: Accounts,
        aliases: HashMap<String, Vec<String>>,
        repo_roots: Vec<String>,
    ) -> EngineV3 {
        // A project a dedicated account names is a project, even before any rule or fix does.
        for p in accounts.list.iter().filter_map(|a| a.dedicated.clone()) {
            if !engine.project_names.contains(&p) {
                engine.project_names.push(p);
            }
        }
        let repo_roots: Vec<String> = repo_roots
            .into_iter()
            .map(|r| r.trim_end_matches('/').to_string())
            .collect();
        let mut v = EngineV3 {
            engine,
            accounts,
            aliases,
            repo_roots,
            claude_links: HashMap::new(),
            class_defaults: HashMap::new(),
            repo_finder: RepoFinder::on_disk(&std::env::var("HOME").unwrap_or_default()),
            app_kinds: AppKinds::default(),
            compiled: Vec::new(),
            words_index: WordIndex {
                phrases: HashMap::new(),
                max_words: 1,
                projects: Vec::new(),
            },
            repo_folders: Vec::new(),
            broad_folders: Vec::new(),
            life: HashMap::new(),
            life_max_words: 1,
            default_project: None,
        };
        v.rebuild();
        v
    }

    /// Recomputes what depends on the rules, projects, aliases and repos. Call after changing them.
    pub fn rebuild(&mut self) {
        self.default_project = self.engine.rules.default_project.clone();
        let probe_class = |bundle: &str| {
            let probe = Window {
                bundle_id: bundle.to_string(),
                ..Default::default()
            };
            self.engine.catalog.lookup(&probe).and_then(|e| e.class)
        };
        let mut compiled = Vec::new();
        for (idx, r) in self.engine.rules.rules.iter().enumerate() {
            let c = &r.when;
            let folder_only = c.project.as_deref().is_some_and(|p| p.contains('/'))
                && c.title.is_none()
                && c.domain.is_none()
                && c.account.is_none();
            let (base, restatable) = if c.title.is_some() || c.domain.is_some() {
                (
                    Scope::Narrow,
                    c.title.is_none()
                        && c.app.is_none()
                        && c.account.is_none()
                        && c.project.is_none(),
                )
            } else if let Some(p) = &c.project {
                (
                    if broad_folder(p, &self.repo_roots) {
                        Scope::Broad
                    } else {
                        Scope::Narrow
                    },
                    false,
                )
            } else if let Some(app) = &c.app {
                if c.account.is_some() {
                    (Scope::Account, false)
                } else {
                    // A container app (a browser, Slack, Claude) holds many projects; an app the
                    // catalog does not know, or a tool, is a direct app rule.
                    let container = probe_class(app).is_some_and(|k| {
                        matches!(
                            k,
                            Class::Open
                                | Class::WorkChat
                                | Class::AskingAi
                                | Class::Email
                                | Class::Supporting
                        )
                    });
                    (
                        if container {
                            Scope::Broad
                        } else {
                            Scope::Narrow
                        },
                        !container,
                    )
                }
            } else if c.account.is_some() {
                (Scope::Account, false)
            } else {
                (Scope::Broad, false)
            };
            compiled.push(CompiledRule {
                rule: r.clone(),
                idx,
                specificity: specificity(c),
                base,
                restatable: restatable && r.sets_category,
                folder_only,
            });
        }
        let folders: Vec<(String, String)> = self
            .engine
            .rules
            .rules
            .iter()
            .filter(|r| r.category == cat::WORK)
            .filter_map(|r| Some((r.when.project.clone()?, r.project.clone()?)))
            .collect();
        let mut repo_folders: Vec<(String, String)> = folders
            .iter()
            .filter(|(f, _)| f.contains('/') && !broad_folder(f, &self.repo_roots))
            .map(|(f, p)| (f.trim_end_matches('/').to_string(), p.clone()))
            .collect();
        repo_folders.sort_by_key(|(f, _)| std::cmp::Reverse(f.len()));
        let mut broad_folders: Vec<(String, String)> = folders
            .iter()
            .filter(|(f, _)| f.contains('/') && broad_folder(f, &self.repo_roots))
            .map(|(f, p)| (f.trim_end_matches('/').to_string(), p.clone()))
            .collect();
        broad_folders.sort_by_key(|(f, _)| std::cmp::Reverse(f.len()));
        self.broad_folders = broad_folders;
        self.words_index = WordIndex::build(
            &self.engine.project_names,
            &self.aliases,
            &folders,
            self.default_project.as_deref(),
        );
        self.repo_folders = repo_folders;
        self.compiled = compiled;
        self.life.clear();
        for (ws, class) in LIFE_WORDS {
            for w in *ws {
                self.life_max_words = self.life_max_words.max(w.split(' ').count());
                self.life.insert((*w).to_string(), *class);
            }
        }
    }

    fn is_default(&self, project: &str) -> bool {
        self.default_project.as_deref() == Some(project)
    }

    pub fn project_words(&self, text: &str) -> Option<String> {
        self.words_index.find(text).map(str::to_string)
    }

    // ---- class ----------------------------------------------------------------------------

    fn entry(&self, w: &Window) -> Option<&Entry> {
        self.engine.catalog.lookup(w)
    }

    /// A known site named by the title of a browser window whose address was not read (a page
    /// still loading, an address bar that did not answer). Weaker than an address: see
    /// `Prepared::title_site`.
    fn title_site(&self, w: &Window) -> Option<&Entry> {
        if w.domain.as_deref().is_some_and(|d| !d.trim().is_empty()) {
            return None;
        }
        let browser = self.engine.catalog.lookup(w).is_some_and(|e| e.class == Some(Class::Open));
        if !browser {
            return None;
        }
        self.engine.catalog.site_in_title(w.title.as_deref()?)
    }

    /// The class an app on no list declares for itself (see `AppKinds`): only for an app's own
    /// window, never a site in a browser.
    fn declared(&self, w: &Window) -> Option<Class> {
        if w.domain.as_deref().is_some_and(|d| !d.trim().is_empty()) || w.private {
            return None;
        }
        self.app_kinds.class_of(&w.bundle_id)
    }

    fn life_class(&self, title: &str) -> Option<Class> {
        let w = words(title);
        let ws: Vec<&str> = w.split(' ').filter(|s| !s.is_empty()).collect();
        if ws.iter().any(|x| WORK_VETO_WORDS.contains(x)) {
            return None;
        }
        (0..ws.len()).find_map(|i| {
            (1..=self.life_max_words.min(ws.len() - i))
                .find_map(|n| self.life.get(&ws[i..i + n].join(" ")).copied())
        })
    }

    /// What the window is, with one line on why.
    pub fn class_of(&self, w: &Window) -> (Class, String) {
        let title = w.title.as_deref().map(str::trim).unwrap_or("");
        if let Some(e) = self.engine.catalog.call(w) {
            return (Class::Calls, format!("{} call", e.name));
        }
        if let Some((app, _)) = w
            .domain
            .as_deref()
            .filter(|_| !title.is_empty())
            .and_then(|d| web_chat(d, None, title))
        {
            return (
                Class::Messaging,
                format!("{app} in the browser, like the {app} app"),
            );
        }
        let site_or_app = format!(
            "{} {} {}",
            w.domain.as_deref().unwrap_or(""),
            w.app_name,
            w.bundle_id
        )
        .to_lowercase();
        if let Some((k, c)) = EXTRA_CLASSES.iter().find(|(k, _)| site_or_app.contains(k)) {
            return (*c, format!("{k} is {}", c.name()));
        }
        if is_local(w) {
            return (
                Class::Building,
                "A page from a dev server on this Mac".into(),
            );
        }
        if let Some(d) = w.domain.as_deref() {
            if PREVIEW_HOSTS.iter().any(|h| d.ends_with(h)) {
                return (Class::Building, format!("Preview deploy {d}"));
            }
        }
        if NEW_TAB_TITLES.contains(&title.to_lowercase().as_str()) {
            return (Class::Supporting, "A new tab".into());
        }
        let titled = self.title_site(w);
        let entry = titled.or_else(|| self.entry(w));
        if entry.is_none() {
            if let Some(c) = self.declared(w) {
                return (c, format!("{} calls itself {}", app_label(w), declared_words(c)));
            }
        }
        let mut class = entry.and_then(|e| e.class).unwrap_or(Class::Open);
        let mut why = match (titled, entry) {
            (Some(e), _) => format!("The title names {} (no web address was read)", e.name),
            (None, Some(e)) => format!("{} is {}", e.name, class.name()),
            (None, None) => "Not a known app or site".to_string(),
        };
        // The topic of a chat or an email says whether it is life, unless it names a project.
        if matches!(class, Class::AskingAi | Class::Email) {
            if let Some(c) = self
                .life_class(title)
                .filter(|_| self.words_index.find(title).is_none())
            {
                return (
                    c,
                    format!(
                        "{} topic reads as {}",
                        entry.map(|e| e.name.as_str()).unwrap_or("The chat"),
                        c.name()
                    ),
                );
            }
        }
        // A cart or checkout is shopping wherever it is, unless the page names a project.
        if matches!(
            class,
            Class::Open | Class::Scrolling | Class::Reading | Class::Watching | Class::Messaging
        ) {
            let text = format!("{title} {}", w.domain.as_deref().unwrap_or(""));
            let text_words = words(&text);
            if CART_WORDS
                .iter()
                .any(|k| text_words.split(' ').any(|x| x == *k))
                && self.words_index.find(&text).is_none()
            {
                return (Class::Shopping, "A cart or checkout".into());
            }
        }
        // A chat app with no title has no chat open: it says nothing about People or Play.
        if class == Class::Messaging && title.is_empty() {
            return (
                Class::Open,
                "A chat app with no chat open (no title)".into(),
            );
        }
        if class == Class::Open && crate::intent::looks_like_video(title) {
            class = Class::Watching;
            why = "A video file".into();
        }
        (class, why)
    }

    // ---- evidence -------------------------------------------------------------------------

    fn evidence(&self, w: &Window, class: Class) -> Evidence {
        let mut ev = Evidence::default();
        let title = w.title.as_deref().map(str::trim).unwrap_or("");
        if let Some(path) = w.project.as_deref().filter(|p| p.contains('/')) {
            let (repo, folder, unknown) = self.map_repo(path);
            ev.repo = repo;
            ev.repo_folder = folder;
            ev.unknown_repo = unknown;
        }
        // Words in the title, in the site's own domain, in a preview host's subdomain. Words that
        // only repeat the account's own name or org (Claude shows "Altavia" when signed in to it)
        // are not evidence.
        let own = self.account_words(w);
        let app = words(&w.app_name);
        let t = title.strip_prefix("Thread: ").unwrap_or(title);
        let mut text = String::new();
        let only_account = |t: &str| {
            let wt = words(t);
            !own.is_empty() && wt.split(' ').all(|x| x.is_empty() || own.contains(x))
        };
        if !t.is_empty() && words(t) != app && !only_account(t) {
            text.push_str(t);
        }
        if let Some(d) = w.domain.as_deref() {
            text.push(' ');
            text.push_str(&domain_words(d));
        }
        if let Some(p) = self.words_index.find(&text) {
            ev.title_words = Some(Opinion {
                rung: Rung::Words,
                verdict: p.to_string(),
                conf: conf::WORDS,
                source: Source::Catalog,
                evidence: format!("Title or site names {p}"),
                key: "words",
            });
        }
        // Dev and deploy words make a non-Life window Work, with no project of their own.
        if ev.title_words.is_none()
            && matches!(
                class,
                Class::Open
                    | Class::AskingAi
                    | Class::Email
                    | Class::Making
                    | Class::Managing
                    | Class::WorkChat
            )
            && words(t).split(' ').any(|x| WORK_TOPIC_WORDS.contains(&x))
        {
            ev.work_words = Some(Opinion {
                rung: Rung::ProjectEvidence,
                verdict: String::new(),
                conf: conf::WORK_WORDS,
                source: Source::Catalog,
                evidence: "Title talks about a deploy".into(),
                key: "workwords",
            });
        }
        // Screen text (OCR): weaker than any title, site or repo word, only where it may be read.
        if ev.title_words.is_none() && ev.repo.is_none() && class.reads_screen_text() {
            if let Some(p) = w
                .screen_text
                .as_deref()
                .and_then(|s| self.words_index.find_ignoring(s, &own))
            {
                ev.screen_words = Some(Opinion {
                    rung: Rung::ScreenWords,
                    verdict: p.to_string(),
                    conf: conf::SCREEN_WORDS,
                    source: Source::Catalog,
                    evidence: format!("Text on screen names {p}"),
                    key: "screen",
                });
            }
        }
        // A Claude window's project (read from the app, the thread list or the picker).
        if is_claude(w) {
            if let Some(cp) = w.project.as_deref().filter(|p| !p.contains('/')) {
                let linked = self
                    .claude_links
                    .get(&cp.to_lowercase())
                    .and_then(|repo| self.repo_project(repo));
                let named = self
                    .engine
                    .rules
                    .rules
                    .iter()
                    .find(|r| {
                        r.category == cat::WORK
                            && r.when.project.as_deref().is_some_and(|p| p.eq_ignore_ascii_case(cp))
                            && r.project.is_some()
                    })
                    .and_then(|r| r.project.clone())
                    .or(linked)
                    .or_else(|| self.words_index.find(cp).map(str::to_string));
                if let Some(p) = named.as_deref() {
                    ev.claude = Some(Opinion {
                        rung: Rung::ClaudeProject,
                        verdict: p.to_string(),
                        conf: conf::CLAUDE_PROJECT,
                        source: Source::Catalog,
                        evidence: format!("Claude project {cp}"),
                        key: "claude",
                    });
                }
            }
        }
        ev
    }

    /// A folder's repo mapped to a project: a folder rule on exactly that repo, else the repo
    /// folder's name matching a project name or alias, else (no project of its own) the broad
    /// folder rule covering it, else an unknown repo.
    fn map_repo(&self, path: &str) -> (Option<Opinion>, Option<Opinion>, Option<String>) {
        let path = path.trim_end_matches('/');
        // No real git repo (no .git at or above the folder, below home): no repo rung. A plain
        // folder under a broad rule stays a broad rule.
        let Some(root) = self.repo_finder.find(path, &self.repo_roots) else {
            return (None, None, None);
        };
        let at_or_below = |f: &str| f == root || f.starts_with(&format!("{root}/"));
        let holds = |f: &str| path == f || path.starts_with(&format!("{f}/"));
        let name_of = root.as_str();
        let repo_op = |p: &str, evidence: String| Opinion {
            rung: Rung::Repo,
            verdict: p.to_string(),
            conf: conf::REPO,
            source: Source::Catalog,
            evidence,
            key: "folder",
        };
        // 1. An explicit repo rule.
        if let Some((f, p)) = self
            .repo_folders
            .iter()
            .find(|(f, _)| holds(f) && at_or_below(f))
        {
            return (
                Some(repo_op(p, format!("Repo {}", folder_name(f)))),
                None,
                None,
            );
        }
        // 2. The repo's own name.
        if let Some(p) = self.words_index.find(folder_name(name_of)) {
            return (
                Some(repo_op(
                    p,
                    format!("Folder {} names {p}", folder_name(name_of)),
                )),
                None,
                None,
            );
        }
        let broad = self.broad_folders.iter().find(|(f, _)| holds(f));
        // 3. A parent folder's name, nearest first, up to the broad folder (or home).
        let mut dir = name_of;
        while let Some(at) = dir.rfind('/') {
            dir = &dir[..at];
            let stop = match broad {
                Some((f, _)) => dir == f.trim_end_matches('/'),
                None => dir == self.repo_finder.home(),
            };
            if stop || dir.is_empty() || dir == self.repo_finder.home() {
                break;
            }
            if let Some(p) = self.words_index.find(folder_name(dir)) {
                return (
                    Some(repo_op(
                        p,
                        format!(
                            "Parent folder {} names {p} (repo {})",
                            folder_name(dir),
                            folder_name(name_of)
                        ),
                    )),
                    None,
                    None,
                );
            }
        }
        // 4. (The title's project word, then) the broad folder rule covering it.
        if let Some((f, p)) = broad {
            return (
                None,
                Some(Opinion {
                    rung: Rung::Repo,
                    verdict: p.clone(),
                    conf: conf::REPO_FOLDER_RULE,
                    source: Source::Rule,
                    evidence: format!(
                        "Folder rule {} covers repo {}",
                        folder_name(f),
                        folder_name(name_of)
                    ),
                    key: "folder",
                }),
                None,
            );
        }
        (None, None, Some(root))
    }

    /// A Claude desktop project that already maps to a project of its own: a rule on it, a link you
    /// made, or a name that is a project's name. Such a project needs no link question.
    pub fn claude_project_mapped(&self, cp: &str) -> bool {
        self.claude_links.contains_key(&cp.to_lowercase())
            || self.engine.rules.rules.iter().any(|r| {
                r.when.project.as_deref().is_some_and(|p| p.eq_ignore_ascii_case(cp)) && r.project.is_some()
            })
            || self.words_index.find(cp).is_some()
    }

    /// The project a repo path resolves to by its own mapping (used to link Claude projects).
    pub fn repo_project(&self, path: &str) -> Option<String> {
        let (repo, folder, _) = self.map_repo(path);
        repo.or(folder).map(|o| o.verdict)
    }

    /// The words of a window's account name, its table row's pattern and the project it is
    /// dedicated to: what the app's own UI shows about who is signed in.
    fn account_words(&self, w: &Window) -> HashSet<String> {
        let mut out = HashSet::new();
        let mut add = |s: &str| {
            for t in words(s).split(' ').filter(|t| !t.is_empty()) {
                out.insert(t.to_string());
            }
        };
        if let Some(a) = w.account.as_deref() {
            add(a);
            if let Some(row) = self.accounts.find(w) {
                add(&row.pattern);
                if let Some(d) = &row.dedicated {
                    add(d);
                }
            }
        }
        out
    }

    fn best<'a>(
        &'a self,
        hits: &[Hit],
        pred: impl Fn(&CompiledRule, Scope) -> bool,
    ) -> Option<&'a CompiledRule> {
        hits.iter()
            .filter(|h| pred(&self.compiled[h.rule], h.scope))
            .map(|h| &self.compiled[h.rule])
            .max_by_key(|c| (c.specificity, std::cmp::Reverse(c.idx)))
    }

    // ---- context --------------------------------------------------------------------------

    pub fn context<'a>(&self, windows: &'a [Window]) -> Context<'a> {
        let mut order: Vec<usize> = (0..windows.len()).collect();
        order.sort_by_key(|&i| windows[i].start);
        let mut position = vec![0; windows.len()];
        for (p, &i) in order.iter().enumerate() {
            position[i] = p;
        }
        let max_ms = windows.iter().map(Window::ms).max().unwrap_or(0);
        let prepared = windows
            .iter()
            .map(|w| {
                let (class, class_why) = self.class_of(w);
                let facts = Facts::of(w);
                let hits: Vec<Hit> = self
                    .compiled
                    .iter()
                    .enumerate()
                    .filter(|(_, c)| c.rule.when.matches(&facts))
                    .map(|(rule, c)| {
                        let demoted = c.restatable
                            && class.firmness() == Firmness::Lean
                            && class.category() == Some(c.rule.category.as_str());
                        Hit {
                            rule,
                            scope: if demoted { Scope::Broad } else { c.base },
                        }
                    })
                    .collect();
                let narrow_project = self
                    .best(&hits, |c, s| {
                        s == Scope::Narrow
                            && c.rule.category == cat::WORK
                            && c.rule.project.is_some()
                            && !c.folder_only
                    })
                    .map(|c| {
                        (
                            c.rule.project.clone().unwrap_or_default(),
                            c.rule.label.clone(),
                        )
                    });
                let evidence = self.evidence(w, class);
                Prepared {
                    class,
                    class_why,
                    title_site: self.title_site(w).is_some()
                        || (self.entry(w).is_none() && self.declared(w).is_some()),
                    hits,
                    evidence,
                    narrow_project,
                }
            })
            .collect();
        Context {
            windows,
            order,
            position,
            prepared,
            max_ms,
        }
    }

    /// The project of the work around a window (within 30 minutes), when one dominates it.
    fn nearby(&self, ctx: &Context, i: usize) -> Option<String> {
        let w = &ctx.windows[i];
        let hi = ctx
            .order
            .partition_point(|&j| ctx.windows[j].start < w.end + NEAR);
        let mut by: HashMap<&str, i64> = HashMap::new();
        let mut total = 0;
        for &j in ctx.order[..hi].iter().rev() {
            let o = &ctx.windows[j];
            if o.start < w.start - NEAR - ctx.max_ms {
                break;
            }
            if j == i || o.end <= w.start - NEAR {
                continue;
            }
            let p = &ctx.prepared[j];
            if let Some(proj) = p
                .evidence
                .own_project()
                .or(p.narrow_project.as_ref().map(|(n, _)| n.as_str()))
            {
                *by.entry(proj).or_default() += o.ms();
                total += o.ms();
            }
        }
        let (proj, ms) = by.into_iter().max_by_key(|(_, ms)| *ms)?;
        (ms >= conf::NEARBY_MIN_MS && ms as f64 >= total as f64 * conf::NEARBY_SHARE)
            .then(|| proj.to_string())
    }

    /// The old engine's preview and Claude neighbour logic, over the windows within two hours.
    fn old_neighbour(&self, ctx: &Context, i: usize) -> Option<(String, f64, String)> {
        let w = &ctx.windows[i];
        if !(is_local(w) || is_unread_claude(w)) {
            return None;
        }
        let (lo, hi) = (
            w.start - conf::NEIGHBOUR_SCOPE_MS,
            w.end + conf::NEIGHBOUR_SCOPE_MS,
        );
        let from = ctx
            .order
            .partition_point(|&j| ctx.windows[j].start < lo - ctx.max_ms);
        let to = ctx.order.partition_point(|&j| ctx.windows[j].start < hi);
        let near: Vec<Window> = ctx.order[from..to]
            .iter()
            .map(|&j| &ctx.windows[j])
            .filter(|o| o.end > lo)
            .cloned()
            .collect();
        self.engine.neighbour_project(w, &near)
    }

    // ---- labeling -------------------------------------------------------------------------

    /// Labels one window alone (no neighbours, no Supporting inheritance).
    pub fn label(&self, w: &Window, edit: Option<&Override>, ai: Option<&Label>) -> Label {
        let one = std::slice::from_ref(w);
        let ctx = self.context(one);
        sort_out(self.label_at(&ctx, 0, edit, ai))
    }

    /// The (bundle id, lowercase account name) pairs the accounts table does not know yet. They
    /// count as mixed; the app records them so it can ask.
    pub fn unknown_accounts(&self, windows: &[Window]) -> Vec<(String, String)> {
        let mut seen: HashSet<(String, String)> = HashSet::new();
        for w in windows {
            if let Some(a) = w.account.as_deref().filter(|a| !a.is_empty()) {
                if self.accounts.find(w).is_none() {
                    seen.insert((w.bundle_id.clone(), a.to_lowercase()));
                }
            }
        }
        let mut v: Vec<_> = seen.into_iter().collect();
        v.sort();
        v
    }

    /// Labels every window: your edits, stored AI labels, and Supporting windows taking the work around them.
    pub fn label_all(
        &self,
        windows: &[Window],
        edits: &[Override],
        ai: &HashMap<i64, Label>,
    ) -> Vec<Label> {
        let ctx = self.context(windows);
        let index = EditIndex::new(edits);
        let mut out: Vec<Label> = windows
            .iter()
            .enumerate()
            .map(|(i, w)| sort_out(self.label_at(&ctx, i, index.of(w), ai.get(&w.id))))
            .collect();
        let pending: Vec<usize> = (0..windows.len())
            .filter(|&i| {
                out[i]
                    .trace
                    .first()
                    .is_some_and(|t| t.rung == Rung::Supporting.as_str())
            })
            .collect();
        let is_pending: HashSet<usize> = pending.iter().copied().collect();
        for &i in &pending {
            let before = self.side(&ctx, i, true, &is_pending, &out);
            let after = self.side(&ctx, i, false, &is_pending, &out);
            let own = trace_step(
                Rung::Class.as_str(),
                "supporting",
                &ctx.prepared[i].class_why,
            );
            // Only work around it lends anything: a play neighbour never labels a Supporting window.
            let work = |l: &Label| l.category == cat::WORK && l.confidence >= 0.6;
            // Work on both sides but no project they agree on: the catch-all, fairly sure at most.
            let catch_all = |why: &str| {
                let d = self.default_project.clone();
                let mut trace = vec![
                    own.clone(),
                    trace_step(Rung::Inherit.as_str(), cat::WORK, why),
                ];
                if let Some(p) = &d {
                    trace.push(trace_step("project: catch-all", p, why));
                }
                // Work is fairly sure (there is work around it); only the project is not.
                Label {
                    category: cat::WORK.into(),
                    project: d.clone(),
                    confidence: conf::INHERIT_ONE_SIDE,
                    source: Source::Default,
                    why: format!("Supporting app: {why}"),
                    model: None,
                    trace,
                    split: Some(Sureness {
                        category: conf::INHERIT_ONE_SIDE,
                        project: Some(if d.is_some() { conf::INHERIT_ONE_SIDE } else { conf::NO_PROJECT }),
                        lean: None,
                    }),
                }
            };
            // No work around it to lend anything: Unsorted, leaning nowhere.
            let nothing = |why: &str| Label {
                category: cat::UNSORTED.into(),
                project: None,
                confidence: conf::UNSURE,
                source: Source::Default,
                why: CANT_TELL.to_string(),
                model: None,
                trace: vec![
                    own.clone(),
                    trace_step(Rung::Inherit.as_str(), "unsure", why),
                    trace_step(Rung::Unsorted.as_str(), cat::UNSORTED, "nothing around it says what this is"),
                ],
                split: Some(Sureness { category: conf::UNSURE, project: None, lean: None }),
            };
            out[i] = match (before, after) {
                (Some((_, jb)), Some((_, ja))) => {
                    let (b, a) = (&out[jb], &out[ja]);
                    if work(b) && work(a) {
                        match (&b.project, &a.project) {
                            (Some(pb), Some(pa)) if pb == pa => {
                                inherit(&own, b, conf::INHERIT_BOTH_SIDES, "work on both sides")
                            }
                            _ => catch_all("work on both sides, but not the same project"),
                        }
                    } else {
                        nothing("no work on both sides")
                    }
                }
                (Some((_, j)), None) | (None, Some((_, j))) => {
                    let n = &out[j];
                    if work(n) && n.project.is_some() {
                        inherit(&own, n, conf::INHERIT_ONE_SIDE, "work next to it")
                    } else if work(n) {
                        catch_all("work on one side only, no project lent")
                    } else {
                        nothing("no work next to it")
                    }
                }
                (None, None) => nothing("nothing around it"),
            };
        }
        out
    }

    /// The nearest window before (or after) another that is not itself waiting to inherit, with its gap.
    fn side(
        &self,
        ctx: &Context,
        i: usize,
        before: bool,
        pending: &HashSet<usize>,
        labels: &[Label],
    ) -> Option<(i64, usize)> {
        let w = &ctx.windows[i];
        let at = ctx.position[i];
        let mut best: Option<(i64, usize)> = None;
        let mut consider = |j: usize, gap: i64| {
            // A flicker under 3 s, or a window that is itself unsure, is not a side.
            if !pending.contains(&j)
                && ctx.windows[j].ms() >= 3_000
                && labels[j].confidence >= 0.6
                && !ctx.prepared[j].class.is_background()
                && gap < NEAR
                && best.is_none_or(|(g, _)| gap < g)
            {
                best = Some((gap, j));
            }
        };
        if before {
            for &j in ctx.order[..at].iter().rev() {
                let o = &ctx.windows[j];
                if w.start - o.start >= NEAR + ctx.max_ms {
                    break;
                }
                consider(j, (w.start - o.end).max(0));
            }
        } else {
            for &j in &ctx.order[at + 1..] {
                let o = &ctx.windows[j];
                if o.start - w.end >= NEAR {
                    break;
                }
                consider(j, (o.start - w.end).max(0));
            }
        }
        best
    }

    fn label_at(
        &self,
        ctx: &Context,
        i: usize,
        edit: Option<&Override>,
        ai: Option<&Label>,
    ) -> Label {
        let w = &ctx.windows[i];
        if let Some(o) = edit {
            let verdict = format!("{} {}", o.category, o.project.clone().unwrap_or_default());
            return Label {
                category: o.category.clone(),
                project: o.project.clone(),
                confidence: conf::EDIT,
                source: Source::Edit,
                why: "You set this block".into(),
                model: None,
                trace: vec![trace_step(
                    Rung::Edit.as_str(),
                    verdict.trim(),
                    "You set this block",
                )],
                split: Some(Sureness {
                    category: conf::EDIT,
                    project: (o.category == cat::WORK).then_some(conf::EDIT),
                    lean: None,
                }),
            };
        }
        let p = &ctx.prepared[i];
        let memory = self.engine.learner.memory.get(&w.key());
        let narrow_category = self.best(&p.hits, |c, s| s == Scope::Narrow && c.rule.sets_category);
        if p.class == Class::Messaging && narrow_category.is_none() && memory.is_none() {
            if let Some(l) = self.web_chat_label(w, &p.class_why) {
                return l;
            }
        }
        // Supporting windows wait for their neighbours, unless a rule or fix speaks for them.
        // A window with its own dedicated account speaks for itself (a new tab in the Altavia
        // Chrome profile is Altavia) before it inherits from its neighbours.
        let own_account = self.accounts.find(w).is_some_and(|a| a.dedicated.is_some());
        if p.class == Class::Supporting
            && narrow_category.is_none()
            && memory.is_none()
            && !own_account
        {
            return Label {
                category: cat::WORK.into(),
                project: None,
                confidence: conf::UNSURE,
                source: Source::Default,
                why: p.class_why.clone(),
                model: None,
                trace: vec![trace_step(
                    Rung::Supporting.as_str(),
                    "inherits",
                    "takes the label of the work around it",
                )],
                split: None,
            };
        }
        let acct = self.accounts.find(w);
        let dedicated = acct.and_then(|a| a.dedicated.clone());
        let mixed_account =
            dedicated.is_none() && w.account.as_deref().is_some_and(|a| !a.is_empty());
        let mut trace = vec![trace_step(
            Rung::Class.as_str(),
            &p.class.name(),
            &p.class_why,
        )];

        let category =
            self.category_ladder(w, p, narrow_category, memory, dedicated.as_deref(), ai);
        for o in &category.ops {
            trace.push(trace_step(o.rung.as_str(), &o.verdict, &o.evidence));
        }
        let (cat_name, mut cat_conf, source, mut why) = match category.ops.first() {
            Some(d) => (
                d.verdict.clone(),
                category.confidence,
                d.source,
                d.evidence.clone(),
            ),
            None => {
                let guess = self
                    .entry(w)
                    .map(|e| e.default.clone())
                    .unwrap_or_else(|| cat::WORK.into());
                trace.push(trace_step(
                    Rung::Unsure.as_str(),
                    "unsure",
                    &format!("no rung could answer (leaning {guess})"),
                ));
                (
                    guess,
                    conf::UNSURE,
                    Source::Default,
                    "Nothing decided it".to_string(),
                )
            }
        };
        // A category only the classifier or the stored local AI guessed has nothing real behind it
        // unless the work around it (neighbours) names a project: otherwise it is "can't tell".
        let guessed = matches!(
            category.ops.first().map(|o| o.rung),
            Some(Rung::Classifier | Rung::LocalAi)
        );
        let cant_tell = |mut trace: Vec<TraceStep>, cat_name: String| {
            trace.push(trace_step(
                Rung::Unsure.as_str(),
                "unsure",
                "only the classifier or the local AI guessed",
            ));
            Label {
                category: cat_name,
                project: None,
                confidence: conf::UNSURE,
                source: Source::Default,
                why: CANT_TELL.to_string(),
                model: None,
                trace,
                split: None,
            }
        };
        if cat_name != cat::WORK {
            if guessed {
                return cant_tell(trace, cat_name);
            }
            return Label {
                category: cat_name,
                project: None,
                confidence: cat_conf,
                source,
                why,
                model: None,
                trace,
                split: None,
            };
        }
        // A professional network says Work and nothing more: the project is a rule of yours or
        // the catch-all, never the classifier's guess nor the work around it.
        let no_guess = p.class == Class::Networking || p.evidence.work_words.is_some();
        let pr = self.project_ladder(
            ctx,
            i,
            narrow_category,
            memory,
            dedicated.as_deref().zip(acct),
            mixed_account,
            ai,
            no_guess,
        );
        // Claude windows next to it naming the project are real evidence that this is work.
        let own_topic = w.title.as_deref().is_some_and(|t| {
            let t = t.trim();
            !t.is_empty() && words(t) != words(&w.app_name)
        });
        // An unreadable Claude window amid Claude windows naming a project is that work: the
        // windows around it lend the category too, fairly sure.
        let lent = pr.neighbour_backed && (!own_topic || is_unread_claude(w));
        if lent && (category.ops.is_empty() || guessed) && cat_name == cat::WORK {
            cat_conf = conf::INHERIT_ONE_SIDE;
            trace.push(trace_step(
                Rung::Neighbours.as_str(),
                cat::WORK,
                "the Claude windows around it are work",
            ));
        }
        let guessed = guessed && !lent;
        for o in &pr.ops {
            trace.push(trace_step(
                &format!("project: {}", o.rung.as_str()),
                &o.verdict,
                &o.evidence,
            ));
        }
        match &pr.conflict {
            Some((verdict, ev)) => trace.push(trace_step(Rung::Conflict.as_str(), verdict, ev)),
            None if pr.ops.is_empty() => trace.push(trace_step(
                "project: unsure",
                "no project",
                "nothing named one",
            )),
            None => {}
        }
        if let Some(n) = &pr.note {
            why = format!("{why}; {n}");
        }
        if let Some(r) = pr.unknown_repo.as_deref().filter(|_| pr.catch_all) {
            trace.push(trace_step(
                Label::UNKNOWN_REPO_RUNG,
                Label::UNKNOWN_REPO_VERDICT,
                r,
            ));
        }
        let project_guessed = matches!(
            pr.ops.first().map(|o| o.rung),
            Some(Rung::Classifier | Rung::LocalAi)
        );
        // The catch-all only fills once Work stands on real evidence.
        if guessed && (pr.ops.is_empty() || project_guessed || pr.catch_all) {
            return cant_tell(trace, cat_name);
        }
        // Two confidences, never mixed (Ayadi, Dec 6): how sure the category is, and apart from
        // it how sure the project is. An unsure project never makes Work itself unsure.
        let mut confidence = cat_conf;
        let mut project_conf = if pr.catch_all { cat_conf } else { pr.confidence };
        let mut project = pr.project;
        if project_guessed {
            // The classifier and the local AI are weak hints: they never name a project.
            project = None;
            project_conf = project_conf.min(conf::NO_PROJECT);
        }
        // The catch-all is never sure by itself, unless your own rule or fix said work.
        let own_say = matches!(
            category.ops.first().map(|o| o.rung),
            Some(Rung::NarrowRule | Rung::ExactFix)
        );
        if pr.catch_all && !own_say {
            project_conf = project_conf.min(conf::WEAK_MAX);
            // With projects of your own to choose from, Work nothing ties to one is a question
            // ("which project?"), not a quiet "No project": a tester's week of terminal work sat in
            // the catch-all and Quick check never asked (a tester, Dec 7). Work itself stays sure.
            if self.engine.project_names.iter().any(|p| Some(p.as_str()) != self.default_project.as_deref()) {
                project_conf = project_conf.min(conf::NO_PROJECT);
            }
        }
        // Classifier or AI alone (with a real project from the work around it) is never fairly
        // sure of the category: it ends up Unsorted, leaning Work.
        if guessed {
            confidence = confidence.min(conf::WEAK_MAX_GUESS);
        }
        // A bare app rule on a window with no title (a Chrome app, say) has no title to back it.
        let untitled = w.title.as_deref().is_none_or(|t| t.trim().is_empty());
        let bare_app = |c: &CompiledRule| {
            let t = &c.rule.when;
            t.app.is_some()
                && t.title.is_none()
                && t.domain.is_none()
                && t.account.is_none()
                && t.project.is_none()
        };
        if untitled
            && self
                .best(&p.hits, |c, s| {
                    s == Scope::Narrow && c.rule.project.is_some()
                })
                .or(narrow_category)
                .is_some_and(bare_app)
        {
            confidence = confidence.min(conf::WEAK_MAX);
            project_conf = project_conf.min(conf::WEAK_MAX);
        }
        Label {
            category: cat_name,
            project,
            confidence,
            source,
            why,
            model: None,
            trace,
            split: Some(Sureness { category: confidence, project: Some(project_conf), lean: None }),
        }
    }

    /// The web version of a chat app takes the label of its desktop app (so your own rule on the
    /// desktop app carries over), Play by default, and is sure.
    fn web_chat_label(&self, w: &Window, why: &str) -> Option<Label> {
        let title = w.title.as_deref().unwrap_or("");
        let (app, bundle) = web_chat(w.domain.as_deref()?, None, title)?;
        let desktop = Window {
            bundle_id: bundle.into(),
            app_name: app.into(),
            domain: None,
            account: None,
            project: None,
            screen_text: None,
            ..w.clone()
        };
        let known = self.engine.catalog.lookup(&desktop).is_some();
        let mut l = if known {
            self.label(&desktop, None, None)
        } else {
            Label {
                category: cat::PLAY.into(),
                project: None,
                confidence: conf::FIRM_CLASS,
                source: Source::Catalog,
                why: why.into(),
                model: None,
                trace: vec![],
                split: None,
            }
        };
        l.confidence = l.confidence.max(conf::STRONG);
        if let Some(s) = l.split.as_mut() {
            s.category = s.category.max(conf::STRONG);
        }
        let mut trace = vec![trace_step(Rung::Class.as_str(), "messaging", why)];
        trace.push(trace_step(
            "web chat",
            &l.category,
            &format!("{why} (it follows the {app} app)"),
        ));
        trace.extend(l.trace.drain(..));
        l.trace = trace;
        l.why = why.into();
        Some(sort_out(l))
    }

    /// Rungs 2 to 8 of the category ladder; the first opinion decides, the rest agree or disagree.
    fn category_ladder(
        &self,
        w: &Window,
        p: &Prepared,
        narrow_category: Option<&CompiledRule>,
        memory: Option<&(String, Option<String>)>,
        dedicated: Option<&str>,
        ai: Option<&Label>,
    ) -> CategoryResult {
        let ev = &p.evidence;
        let rule_text = |c: &CompiledRule| {
            if c.rule.label.is_empty() {
                c.rule.when.describe()
            } else {
                c.rule.label.clone()
            }
        };
        // Personal is the catch-all, never a reason to call something work; screen text never tips.
        let tip: Option<Opinion> = p
            .narrow_project
            .as_ref()
            .map(|(proj, l)| Opinion {
                rung: Rung::NarrowRule,
                verdict: proj.clone(),
                conf: conf::TIP_MAX,
                source: Source::Rule,
                evidence: format!("Rule {l}"),
                key: "rule",
            })
            .or_else(|| ev.repo.clone())
            .or_else(|| ev.claude.clone())
            .or_else(|| ev.title_words.clone())
            .filter(|o| !self.is_default(&o.verdict))
            // A Claude project you linked to a repo is work even when the repo's project is the
            // catch-all (your own site).
            .or_else(|| ev.claude.clone())
            .or_else(|| {
                // A repo under a folder rule is work even when the folder's project is the catch-all.
                ev.repo_folder.as_ref().map(|o| Opinion {
                    conf: conf::REPO,
                    ..o.clone()
                })
            })
            .or_else(|| {
                ev.unknown_repo.as_ref().map(|r| Opinion {
                    rung: Rung::Repo,
                    verdict: String::new(),
                    conf: conf::REPO,
                    source: Source::Catalog,
                    evidence: format!("Repo {} (no project yet)", folder_name(r)),
                    key: "folder",
                })
            })
            .or_else(|| ev.work_words.clone());
        let tip_conf = |o: &Opinion| {
            ((o.conf.min(conf::TIP_MAX) - conf::TIP_DISCOUNT) * 100.0).round() / 100.0
        };
        let op = |rung, verdict: &str, conf, source, evidence: String, key| Opinion {
            rung,
            verdict: verdict.into(),
            conf,
            source,
            evidence,
            key,
        };
        let mut ops: Vec<Opinion> = Vec::new();
        if let Some(c) = narrow_category {
            ops.push(op(
                Rung::NarrowRule,
                &c.rule.category,
                conf::NARROW_RULE,
                Source::Rule,
                rule_text(c),
                "rule",
            ));
        }
        if let Some((c, _)) = memory {
            ops.push(op(
                Rung::ExactFix,
                c,
                conf::EXACT_FIX,
                Source::Learned,
                "You fixed this same window before".into(),
                "fix",
            ));
        }
        let own_default = self.class_defaults.get(&p.class).cloned();
        // Your broad rules, and rules naming an app and an account, are defaults: the most specific first, then the newest.
        let broad = self.best(&p.hits, |c, s| {
            matches!(s, Scope::Broad | Scope::Account) && c.rule.sets_category
        });
        let broad_op = |c: &CompiledRule| {
            op(
                Rung::BroadRule,
                &c.rule.category,
                conf::BROAD_RULE,
                Source::Rule,
                rule_text(c),
                "rule",
            )
        };
        // A rule naming this site or app is more specific than your default for its whole kind:
        // with one, it decides alone, and neither your default nor the built-in class has a say.
        let broad_first = own_default.is_some() && broad.is_some();
        let firmness = if broad_first {
            None
        } else if own_default.is_some() {
            Some(Firmness::Firm)
        } else {
            Some(p.class.firmness())
        };
        match firmness {
            None => ops.push(broad_op(broad.unwrap())),
            Some(Firmness::Firm) => {
                // A personal call is people chat: Play, with People on top of it.
                let personal_call = p.class == Class::Calls
                    && self.engine.catalog.call(w).and_then(|e| e.calls.as_deref())
                        == Some("personal");
                let (c, source, why) = if let Some(d) = own_default.as_deref() {
                    (
                        d,
                        Source::Rule,
                        format!("Your default for {}", p.class.group_name()),
                    )
                } else if personal_call {
                    (cat::PLAY, Source::Catalog, p.class_why.clone())
                } else {
                    (
                        p.class.category().unwrap_or(cat::OTHER),
                        Source::Catalog,
                        p.class_why.clone(),
                    )
                };
                let sure = if p.title_site && own_default.is_none() { conf::LEAN } else { conf::FIRM_CLASS };
                ops.push(op(Rung::FirmClass, c, sure, source, why, "class"));
            }
            Some(Firmness::Lean) => {
                let lean = p.class.category().unwrap_or(cat::OTHER);
                match (&tip, lean) {
                    (Some(t), c) if c != cat::WORK => ops.push(op(
                        Rung::LeanTipped,
                        cat::WORK,
                        tip_conf(t),
                        Source::Catalog,
                        format!("{} ({})", p.class_why, t.evidence),
                        "class",
                    )),
                    (Some(t), _) => {
                        let c = if dedicated.is_some() {
                            conf::LEAN_WITH_EVIDENCE_AND_ACCOUNT
                        } else {
                            conf::LEAN_WITH_EVIDENCE
                        };
                        ops.push(op(
                            Rung::LeanClass,
                            lean,
                            c,
                            Source::Catalog,
                            format!("{}; {}", p.class_why, t.evidence),
                            "class",
                        ));
                    }
                    (None, c) if c == cat::WORK && dedicated.is_some() => {
                        ops.push(op(
                            Rung::LeanClass,
                            lean,
                            conf::LEAN_WITH_EVIDENCE,
                            Source::Catalog,
                            format!("{}; its account is dedicated to a project", p.class_why),
                            "class",
                        ));
                    }
                    (None, _) => ops.push(op(
                        Rung::LeanClass,
                        lean,
                        conf::LEAN,
                        Source::Catalog,
                        p.class_why.clone(),
                        "class",
                    )),
                }
            }
            Some(Firmness::Open) => {
                if let Some(t) = &tip {
                    ops.push(op(
                        Rung::ProjectEvidence,
                        cat::WORK,
                        tip_conf(t),
                        Source::Catalog,
                        t.evidence.clone(),
                        "class",
                    ));
                } else if let Some(d) = dedicated {
                    ops.push(op(
                        Rung::DedicatedAccount,
                        cat::WORK,
                        conf::DEDICATED_ACCOUNT_OPEN,
                        Source::Catalog,
                        format!("Account is dedicated to {d}"),
                        "account",
                    ));
                }
            }
            // A Supporting window in an account dedicated to a project (a new tab in a client's
            // Chrome profile) is that work, fairly sure.
            Some(Firmness::Inherit) => {
                if let Some(d) = dedicated {
                    ops.push(op(
                        Rung::DedicatedAccount,
                        cat::WORK,
                        conf::INHERIT_ONE_SIDE,
                        Source::Catalog,
                        format!("Account is dedicated to {d}"),
                        "account",
                    ));
                }
            }
        }
        if let Some(c) = broad.filter(|_| !broad_first) {
            ops.push(broad_op(c));
        }
        if ops.is_empty() && self.engine.learner.category.trained() {
            let when = crate::label::When::of(w.start, w.utc_offset_min);
            if let Some((c, prob)) = self
                .engine
                .learner
                .category
                .predict(&w.features_text(when.local_hour, when.weekend))
                .filter(|(c, prob)| *prob >= 0.6 && self.engine.categories.contains(c))
            {
                ops.push(op(
                    Rung::Classifier,
                    &c,
                    (prob * 0.9).min(conf::CLASSIFIER_CAP),
                    Source::Classifier,
                    format!(
                        "Learned from {} of your fixes ({:.0}% sure)",
                        self.engine.learner.fixes,
                        prob * 100.0
                    ),
                    "classifier",
                ));
            }
        }
        if ops.is_empty() {
            if let Some(a) = ai {
                ops.push(op(
                    Rung::LocalAi,
                    &a.category,
                    a.confidence.min(conf::AI_CAP),
                    Source::Ai,
                    a.why.clone(),
                    "ai",
                ));
            }
        }
        let confidence = match ops.first() {
            Some(d) => settle(
                d,
                &ops[1..],
                d.rung == Rung::NarrowRule || d.rung == Rung::ExactFix,
            ),
            None => conf::UNSURE,
        };
        CategoryResult { ops, confidence }
    }

    /// The project ladder for a window whose category is work.
    #[allow(clippy::too_many_arguments)]
    fn project_ladder(
        &self,
        ctx: &Context,
        i: usize,
        narrow_category: Option<&CompiledRule>,
        memory: Option<&(String, Option<String>)>,
        dedicated: Option<(&str, &Account)>,
        mixed_account: bool,
        ai: Option<&Label>,
        no_guess: bool,
    ) -> ProjectResult {
        let w = &ctx.windows[i];
        let p = &ctx.prepared[i];
        let ev = &p.evidence;
        let rule_text = |c: &CompiledRule| {
            format!(
                "Rule {}",
                if c.rule.label.is_empty() {
                    c.rule.when.describe()
                } else {
                    c.rule.label.clone()
                }
            )
        };
        let op = |rung, verdict: &str, conf, source, evidence: String, key| Opinion {
            rung,
            verdict: verdict.into(),
            conf,
            source,
            evidence,
            key,
        };
        let mut ops: Vec<Opinion> = Vec::new();
        // Rung 2: a narrow rule naming a project.
        let claude_rule = |c: &CompiledRule| {
            if is_claude_rule(&c.rule.when) {
                "claude"
            } else {
                "rule"
            }
        };
        if let Some(c) =
            narrow_category.filter(|c| c.rule.category == cat::WORK && c.rule.project.is_some())
        {
            ops.push(op(
                Rung::NarrowRule,
                c.rule.project.as_deref().unwrap_or_default(),
                conf::NARROW_RULE,
                Source::Rule,
                rule_text(c),
                claude_rule(c),
            ));
        } else if let Some((proj, l)) = &p.narrow_project {
            let key = self
                .best(&p.hits, |c, s| {
                    s == Scope::Narrow && c.rule.project.as_deref() == Some(proj.as_str())
                })
                .map_or("rule", claude_rule);
            ops.push(op(
                Rung::NarrowRule,
                proj,
                conf::NARROW_RULE,
                Source::Rule,
                format!("Rule {l}"),
                key,
            ));
        }
        // Rung 3: you fixed this same window.
        if let Some((c, Some(proj))) = memory {
            if c == cat::WORK {
                ops.push(op(
                    Rung::ExactFix,
                    proj,
                    conf::EXACT_FIX,
                    Source::Learned,
                    "You fixed this same window before".into(),
                    "fix",
                ));
            }
        }
        // Rung 4: the repo, when a project names it (sure; no conflict logic against the rungs below).
        // Inside the rung: explicit repo rule, repo name, parent folder name, then the covering
        // folder rule. Title words never take the project here (they stay at the words rung).
        if let Some(o) = ev.repo.as_ref() {
            ops.push(o.clone());
        } else if let Some(o) = ev.repo_folder.as_ref() {
            ops.push(o.clone());
        }
        // Rung 5: a dedicated account.
        if let Some((d, a)) = dedicated {
            ops.push(op(
                Rung::DedicatedAccount,
                d,
                conf::DEDICATED_ACCOUNT,
                Source::Catalog,
                format!(
                    "Account {} is dedicated to {d}",
                    w.account.as_deref().unwrap_or(&a.pattern)
                ),
                "account",
            ));
        }
        // Rung 6 and the Claude project: what the window says itself. Screen words are only a
        // fallback, and in a window with no dedicated account they must be confirmed by the work
        // around it.
        let own_len = ops.len();
        for o in [&ev.title_words, &ev.claude].into_iter().flatten() {
            ops.push(o.clone());
        }
        let mut screen_unconfirmed = false;
        if let Some(o) = &ev.screen_words {
            // Screen words never name a project on their own: they only back up or argue with
            // something the window itself already said.
            if !ops.is_empty()
                && (dedicated.is_some()
                    || self.nearby(ctx, i).as_deref() == Some(o.verdict.as_str()))
            {
                ops.push(o.clone());
            } else {
                screen_unconfirmed = true;
            }
        }
        // Rung 7: the Claude windows around it, or the preview deploys open nearby, or the work around it.
        let mut neighbour_backed = false;
        if ops.is_empty() && !no_guess {
            if let Some((proj, c, e)) = self.old_neighbour(ctx, i) {
                neighbour_backed = true;
                ops.push(op(
                    Rung::Neighbours,
                    &proj,
                    c.min(conf::NEIGHBOURS_CAP),
                    Source::Classifier,
                    e,
                    "neighbours",
                ));
            } else if is_claude(w) {
                if let Some(proj) = self.nearby(ctx, i) {
                    ops.push(op(
                        Rung::Neighbours,
                        &proj,
                        conf::NEIGHBOUR_DOMINANT,
                        Source::Classifier,
                        "The work around it is this project".into(),
                        "neighbours",
                    ));
                }
            }
        }
        // Rung 8: classifier, else the stored AI label.
        if ops.is_empty() && !no_guess {
            let when = crate::label::When::of(w.start, w.utc_offset_min);
            let min = if p.class.category() == Some(cat::WORK) {
                conf::CLASSIFIER_PROJECT_MIN
            } else {
                conf::CLASSIFIER_PROJECT_MIN_GUESSED
            };
            if let Some((proj, prob)) = self
                .engine
                .learner
                .project
                .predict(&w.features_text(when.local_hour, when.weekend))
                .filter(|(proj, prob)| proj != "none" && *prob >= min)
            {
                ops.push(op(
                    Rung::Classifier,
                    &proj,
                    (prob * 0.9).min(conf::CLASSIFIER_PROJECT_CAP),
                    Source::Classifier,
                    format!("Learned from {} of your fixes", self.engine.learner.fixes),
                    "classifier",
                ));
            } else if let Some(proj) = ai
                .filter(|a| a.category == cat::WORK)
                .and_then(|a| a.project.as_deref())
            {
                ops.push(op(
                    Rung::LocalAi,
                    proj,
                    conf::AI_PROJECT,
                    Source::Ai,
                    "Labeled by the local model".into(),
                    "ai",
                ));
            }
        }
        // Rung 9: your broad rules naming a project, the most specific first.
        if ops.is_empty() {
            if let Some(c) = self.best(&p.hits, |c, s| {
                s == Scope::Broad && c.rule.project.is_some() && c.rule.category == cat::WORK
            }) {
                let proj = c.rule.project.as_deref().unwrap_or_default();
                if !self.is_default(proj) || c.rule.when.project.is_some() {
                    ops.push(op(
                        Rung::BroadRule,
                        proj,
                        conf::BROAD_PROJECT,
                        Source::Rule,
                        rule_text(c),
                        "rule",
                    ));
                }
            }
        }
        // Rung 10: a mixed (or unknown) account only hints, through a rule you made for it.
        if ops.is_empty() && mixed_account {
            if let Some(c) = self.best(&p.hits, |c, s| {
                s == Scope::Account && c.rule.project.is_some() && c.rule.category == cat::WORK
            }) {
                ops.push(op(
                    Rung::MixedHint,
                    c.rule.project.as_deref().unwrap_or_default(),
                    conf::MIXED_HINT,
                    Source::Rule,
                    format!("Mixed account hints at it ({})", rule_text(c)),
                    "account",
                ));
            }
        }
        let mut result = ProjectResult {
            project: None,
            confidence: conf::NO_PROJECT,
            ops: Vec::new(),
            conflict: None,
            note: None,
            catch_all: false,
            unknown_repo: ev.unknown_repo.clone(),
            neighbour_backed,
        };
        // Rung 11: no project signal at all goes to the catch-all, the lowest rung.
        if ops.is_empty() {
            if let Some(d) = self.default_project.as_deref() {
                ops.push(op(
                    Rung::CatchAll,
                    d,
                    conf::CATCH_ALL,
                    Source::Default,
                    "Nothing named a project: the catch-all for work you do not track one by one"
                        .into(),
                    "catch-all",
                ));
                result.catch_all = true;
            }
        }
        let Some(first) = ops.first().cloned() else {
            if screen_unconfirmed {
                result.note = Some(
                    "text on screen named a project, not confirmed by the work around it".into(),
                );
            }
            return result;
        };
        result.project = Some(first.verdict.clone());
        result.confidence = settle(
            &first,
            &ops[1..],
            matches!(first.rung, Rung::NarrowRule | Rung::ExactFix | Rung::Repo),
        );
        // A dedicated account against what the window itself says.
        if first.rung == Rung::DedicatedAccount {
            let own = &ops[own_len..];
            let agrees = own.iter().any(|o| o.verdict == first.verdict);
            // A title (or other non-screen) disagreement outranks a screen-word one, so the
            // real conflict is never hidden behind the lenient screen-word cap.
            let against = own
                .iter()
                .find(|o| o.verdict != first.verdict && o.rung != Rung::ScreenWords)
                .or_else(|| own.iter().find(|o| o.verdict != first.verdict));
            if let Some(e) = against.filter(|e| {
                !agrees && !self.is_default(&e.verdict) && !self.is_default(&first.verdict)
            }) {
                // Screen words (OCR) can only lower confidence, never take the project from
                // a dedicated account.
                if e.rung != Rung::ScreenWords
                    && self.nearby(ctx, i).as_deref() == Some(e.verdict.as_str())
                {
                    result.project = Some(e.verdict.clone());
                    result.confidence = conf::CONFLICT_WORDS_WIN;
                    result.conflict = Some((
                        e.verdict.clone(),
                        format!(
                            "account says {}, {} says {}; the work within 30 min agrees with {}",
                            first.verdict,
                            e.rung.as_str(),
                            e.verdict,
                            e.verdict
                        ),
                    ));
                    result.note = Some(format!(
                        "{} says {}, the work around it agrees (account says {})",
                        e.rung.as_str(),
                        e.verdict,
                        first.verdict
                    ));
                } else {
                    result.confidence = if e.rung == Rung::ScreenWords {
                        result.confidence.min(conf::CONFLICT_SCREEN_WORDS)
                    } else {
                        conf::CONFLICT_ACCOUNT_WINS
                    };
                    result.conflict = Some((first.verdict.clone(), format!("account says {}, {} says {}; the work within 30 min does not settle it, the account wins", first.verdict, e.rung.as_str(), e.verdict)));
                    result.note = Some(format!(
                        "account says {}, {} says {} and nothing nearby settles it",
                        first.verdict,
                        e.rung.as_str(),
                        e.verdict
                    ));
                }
            }
        }
        // An account against a folder that is no repo (plain ~/code/Personal) is never sure.
        if first.rung == Rung::DedicatedAccount
            && ev.repo.is_none()
            && ev.repo_folder.is_none()
            && w.project.as_deref().is_some_and(|p| p.contains('/'))
        {
            result.confidence = result.confidence.min(conf::WEAK_MAX);
        }
        if result.conflict.is_none() {
            result.note = Some(first.evidence.clone());
        }
        result.ops = ops;
        result
    }
}

struct CategoryResult {
    ops: Vec<Opinion>,
    confidence: f64,
}

struct ProjectResult {
    project: Option<String>,
    confidence: f64,
    ops: Vec<Opinion>,
    conflict: Option<(String, String)>,
    note: Option<String>,
    /// The project is the catch-all: it never makes the label unsure on its own.
    catch_all: bool,
    /// A git repo no project or folder rule names (Quick check asks about it).
    unknown_repo: Option<String>,
    /// The project came from the Claude windows (or deploys) next to this one: real evidence of
    /// work even when the classifier was the only one to say Work.
    neighbour_backed: bool,
}

fn is_claude_rule(c: &Conditions) -> bool {
    c.app.as_deref() == Some(CLAUDE) && c.project.as_deref().is_some_and(|p| !p.contains('/'))
}

/// The decider's confidence: independent agreeing rungs raise it, then a strong disagreeing rung
/// below it caps it. Your own rules and fixes are never capped.
fn settle(decider: &Opinion, rest: &[Opinion], explicit: bool) -> f64 {
    let mut keys: HashSet<&str> = HashSet::from([decider.key]);
    let mut agree = 0.0;
    for o in rest
        .iter()
        .filter(|o| o.verdict == decider.verdict && o.rung != Rung::MixedHint)
    {
        if keys.insert(o.key) {
            agree += 1.0;
        }
    }
    let raised = (decider.conf + conf::AGREE_STEP * agree).min(conf::AGREE_MAX);
    if !explicit
        && rest
            .iter()
            .any(|o| o.verdict != decider.verdict && o.conf >= conf::STRONG)
    {
        raised.min(conf::DISAGREE_CAP)
    } else {
        raised
    }
}

/// A label taken from the window next to a Supporting one: its class step, how it inherited, and
/// the neighbour's own reasons.
fn inherit(own: &TraceStep, from: &Label, cap: f64, side: &str) -> Label {
    let mut trace = vec![
        own.clone(),
        trace_step(Rung::Inherit.as_str(), &from.category, side),
    ];
    trace.extend(
        from.trace
            .iter()
            .filter(|t| t.rung != Rung::Class.as_str())
            .cloned(),
    );
    let category = from.category_confidence().min(cap);
    Label {
        category: from.category.clone(),
        project: from.project.clone(),
        confidence: from.confidence.min(cap),
        source: from.source,
        why: format!("Supporting app: takes the label of the {side}"),
        model: None,
        trace,
        split: Some(Sureness {
            category,
            project: from.project_confidence().map(|p| p.min(cap)),
            lean: None,
        }),
    }
}

/// The last step for every label: fill in the two confidences when a path did not, and send a
/// category under the one 60% line (`Label::ASK`) to Unsorted. Unsorted counts in no other
/// category; it keeps the category it leaned to for Quick check, and the trace says so.
fn sort_out(mut l: Label) -> Label {
    let mut split = l.split.take().unwrap_or(Sureness {
        category: l.confidence,
        project: (l.category == cat::WORK).then_some(l.confidence),
        lean: None,
    });
    if l.category != cat::UNSORTED && l.source != Source::Edit && split.category < Label::ASK {
        l.trace.push(trace_step(
            Rung::Unsorted.as_str(),
            cat::UNSORTED,
            &format!("under 60% sure it is {}: counted in no category until you say", l.category),
        ));
        split.lean = Some(std::mem::replace(&mut l.category, cat::UNSORTED.into()));
        l.project = None;
        split.project = None;
    }
    if l.category != cat::WORK {
        split.project = None;
    }
    l.confidence = split.category;
    l.split = Some(split);
    l
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The accounts these tests run with (the app itself ships none): fragments of account names,
    /// some dedicated to one project, some mixed.
    fn test_accounts() -> Accounts {
        let rows: [(&str, &str, Option<&str>); 12] = [
            (CHROME, "personal", None),
            (CHROME, "altavia.io", Some("Altavia")),
            (CHROME, "glade k12", Some("Glade Software")),
            (CHROME, "hellopinecrest", Some("Pinecrest")),
            (CHROME, "pncr", Some("Pinecrest")),
            (CHROME, "tallgrass", Some("Tallgrass")),
            (SLACK, "altavia", Some("Altavia")),
            (SLACK, "glade software", Some("Glade Software")),
            (SLACK, "pinecrest", Some("Pinecrest")),
            (SLACK, "tallgrass", Some("Tallgrass")),
            (CLAUDE, "personal", None),
            (CLAUDE, "altavia", Some("Altavia")),
        ];
        Accounts { list: rows.into_iter().map(|(b, p, d)| Account { bundle_id: b.into(), pattern: p.into(), exact: false, dedicated: d.map(Into::into) }).collect() }
    }

    /// The aliases these tests run with (the app itself ships none).
    fn test_aliases() -> HashMap<String, Vec<String>> {
        [("Altavia", "alta"), ("MyDay", "uptime"), ("Pinecrest", "pncr")].into_iter().map(|(p, a)| (p.to_string(), vec![a.to_string()])).collect()
    }
    use crate::catalog::Catalog;
    use crate::classifier::{Fix, Learner};
    use crate::rules::RuleSet;
    use std::sync::Arc;

    const CAT: &str = r#"{"id":"app:claude","kind":"app","match":{"bundle_ids":["com.anthropic.claudefordesktop"]},"name":"Claude","default":"work","class":"asking_ai"}
{"id":"site:chatgpt","kind":"site","match":{"domains":["chatgpt.com"]},"name":"ChatGPT","default":"work","class":"asking_ai"}
{"id":"app:chrome","kind":"app","match":{"bundle_ids":["com.google.Chrome"]},"name":"Chrome","default":"work","ambiguous":true,"class":"open"}
{"id":"site:youtube","kind":"site","match":{"domains":["youtube.com"]},"name":"YouTube","default":"play","ambiguous":true,"class":"watching"}
{"id":"site:amazon","kind":"site","match":{"domains":["amazon.com","amazon.fr"]},"name":"Amazon","default":"other","class":"shopping"}
{"id":"site:docs","kind":"site","match":{"domains":["docs.google.com"]},"name":"Google Docs","default":"work","class":"making"}
{"id":"site:github","kind":"site","match":{"domains":["github.com"]},"name":"GitHub","default":"work","class":"building"}
{"id":"site:gmail","kind":"site","match":{"domains":["mail.google.com"]},"name":"Gmail","default":"work","class":"email"}
{"id":"app:slack","kind":"app","match":{"bundle_ids":["com.tinyspeck.slackmacgap"]},"name":"Slack","default":"work","class":"work_chat","calls":"work"}
{"id":"app:whatsapp","kind":"app","match":{"bundle_ids":["net.whatsapp.WhatsApp"]},"name":"WhatsApp","default":"other","people":true,"calls":"personal","class":"messaging"}
{"id":"app:messenger","kind":"app","match":{"bundle_ids":["com.facebook.archon"]},"name":"Messenger","default":"other","people":true,"calls":"personal","class":"messaging"}
{"id":"app:spotify","kind":"app","match":{"bundle_ids":["com.spotify.client"]},"name":"Spotify","default":"play","class":"listening"}
{"id":"app:1password","kind":"app","match":{"bundle_ids":["com.1password.1password"]},"name":"1Password","default":"other","class":"supporting"}
{"id":"app:xcode","kind":"app","match":{"bundle_ids":["com.apple.dt.Xcode"]},"name":"Xcode","default":"work","class":"building"}
{"id":"site:wikipedia","kind":"site","match":{"domains":["wikipedia.org"]},"name":"Wikipedia","default":"work","class":"learning"}
{"id":"app:notion","kind":"app","match":{"bundle_ids":["notion.id"]},"name":"Notion","default":"work","class":"making"}
{"id":"site:meet","kind":"site","match":{"domains":["meet.google.com"]},"name":"Google Meet","default":"work","calls":"work","call_app":true,"class":"calls"}
{"id":"site:messenger","kind":"site","match":{"domains":["messenger.com"]},"name":"Messenger","default":"other","people":true,"calls":"personal","class":"messaging"}
{"id":"site:linkedin","kind":"site","match":{"domains":["linkedin.com"]},"name":"LinkedIn","default":"work","ambiguous":true,"class":"networking"}
{"id":"app:facetime","kind":"app","match":{"bundle_ids":["com.apple.FaceTime"]},"name":"FaceTime","default":"other","people":true,"calls":"personal","call_app":true,"class":"calls"}"#;

    const REPOS: [&str; 2] = [
        "/Users/x/code/Personal/glade-website",
        "/Users/x/code/Personal/Other",
    ];

    fn rule(
        id: &str,
        when: Conditions,
        category: &str,
        project: Option<&str>,
        sets_category: bool,
    ) -> Rule {
        Rule {
            id: id.into(),
            when,
            category: category.into(),
            project: project.map(Into::into),
            label: id.into(),
            sets_category,
        }
    }

    fn engine_with(rules: Vec<Rule>, fixes: &[Fix]) -> EngineV3 {
        let rs = RuleSet {
            rules,
            default_project: Some("Personal".into()),
        };
        let mut base = Engine::new(
            rs,
            Arc::new(Catalog::parse(CAT)),
            Learner::train(fixes),
            vec!["work".into(), "play".into(), "other".into()],
        );
        base.project_names = vec![
            "Altavia".into(),
            "Glade Software".into(),
            "MyDay".into(),
            "Pinecrest".into(),
            "Tallgrass".into(),
            "Personal".into(),
        ];
        EngineV3::with_options(
            base,
            test_accounts(),
            test_aliases(),
            REPOS.iter().map(|s| s.to_string()).collect(),
        )
    }

    fn default_rules() -> Vec<Rule> {
        vec![
            rule(
                "folder glade",
                Conditions {
                    project: Some("/Users/x/code/Personal/glade-website".into()),
                    ..Default::default()
                },
                "work",
                Some("Glade Software"),
                false,
            ),
            rule(
                "folder personal",
                Conditions {
                    project: Some("/Users/x/code/Personal".into()),
                    ..Default::default()
                },
                "work",
                Some("Personal"),
                false,
            ),
            rule(
                "claude myday",
                Conditions {
                    app: Some(CLAUDE.into()),
                    project: Some("MyDay".into()),
                    ..Default::default()
                },
                "work",
                Some("MyDay"),
                true,
            ),
            rule(
                "xcode",
                Conditions {
                    app: Some("com.apple.dt.Xcode".into()),
                    ..Default::default()
                },
                "work",
                Some("MyDay"),
                true,
            ),
        ]
    }

    fn engine() -> EngineV3 {
        engine_with(default_rules(), &[])
    }

    /// Changes the rules of an engine and rebuilds what depends on them.
    fn with_rules(mut e: EngineV3, f: impl FnOnce(&mut Vec<Rule>)) -> EngineV3 {
        f(&mut e.engine.rules.rules);
        e.rebuild();
        e
    }

    #[allow(clippy::too_many_arguments)]
    fn win(
        id: i64,
        app: &str,
        domain: Option<&str>,
        title: &str,
        project: Option<&str>,
        account: Option<&str>,
        min: i64,
        mins: i64,
    ) -> Window {
        Window {
            id,
            bundle_id: app.into(),
            app_name: app.rsplit('.').next().unwrap_or(app).into(),
            domain: domain.map(Into::into),
            title: Some(title.into()),
            project: project.map(Into::into),
            account: account.map(Into::into),
            start: min * 60_000,
            end: (min + mins) * 60_000,
            ..Default::default()
        }
    }

    /// An engine whose apps declare these App Store categories (bundle id, category).
    fn declaring(list: &'static [(&'static str, &'static str)]) -> EngineV3 {
        let mut e = engine();
        e.app_kinds = AppKinds::with_probe(move |b| {
            list.iter().find(|(id, _)| *id == b).map(|(_, c)| c.to_string())
        });
        e
    }

    #[test]
    fn an_app_on_no_list_that_calls_itself_a_developer_tool_is_work() {
        // Orca (Dec 15 2026): a week-old coding tool on no list, 55 minutes Unsorted.
        let e = declaring(&[("com.stablyai.orca", "public.app-category.developer-tools")]);
        let mut w = win(1, "com.stablyai.orca", None, "Orca", None, None, 0, 55);
        w.app_name = "Orca".into();
        let l = e.label(&w, None, None);
        assert_eq!(l.category, cat::WORK, "{l:?}");
        assert!(l.confidence >= Label::ASK && l.confidence < conf::FIRM_CLASS, "{l:?}");
        assert!(l.why.starts_with("Orca calls itself a developer tool"), "{}", l.why);
        // Its helper windows (a "computer use" prompt, a GPU process) are the app's.
        let mut h = win(2, "com.stablyai.orca.computer-use", None, "Enable Orca Computer Use", None, None, 60, 1);
        h.app_name = "Orca Computer Use".into();
        assert_eq!(e.label(&h, None, None).category, cat::WORK);
        // With no probe (tests, the phone) it stays what it was: unsure.
        assert_eq!(engine().label(&w, None, None).category, cat::UNSORTED);
    }

    #[test]
    fn the_list_beats_what_an_app_says_it_is() {
        // Discord and 1Password call themselves developer tools; MyDay's list knows better.
        let e = declaring(&[("net.whatsapp.WhatsApp", "public.app-category.developer-tools")]);
        let w = win(1, "net.whatsapp.WhatsApp", None, "Lina", None, None, 0, 30);
        assert_eq!(e.class_of(&w).0, Class::Messaging);
    }

    #[test]
    fn only_categories_that_say_what_the_time_is_count() {
        assert_eq!(declared_class("public.app-category.developer-tools"), Some(Class::Building));
        assert_eq!(declared_class("public.app-category.graphics-design"), Some(Class::Making));
        assert_eq!(declared_class("public.app-category.puzzle-games"), Some(Class::Gaming));
        for c in ["public.app-category.productivity", "public.app-category.business", "public.app-category.utilities", "public.app-category.entertainment", "public.app-category.video", ""] {
            assert_eq!(declared_class(c), None, "{c}");
        }
        // A browser's web app is never the browser, and a site keeps the site's say.
        let e = declaring(&[("com.google.Chrome", "public.app-category.developer-tools")]);
        let pwa = win(1, "com.google.Chrome.app.agimnkijcaahngcdmfeangaknmldooml", None, "YouTube", None, None, 0, 5);
        assert_eq!(e.class_of(&pwa).0, Class::Open);
    }

    #[test]
    fn helpers_are_their_apps_but_a_maker_is_not_an_app() {
        let p: Vec<&str> = crate::catalog::bundle_and_parents("com.stablyai.orca.helper.GPU").collect();
        assert_eq!(p, ["com.stablyai.orca.helper.GPU", "com.stablyai.orca.helper", "com.stablyai.orca"]);
        let p: Vec<&str> = crate::catalog::bundle_and_parents("com.acme.app2").collect();
        assert_eq!(p, ["com.acme.app2"]);
        let p: Vec<&str> = crate::catalog::bundle_and_parents("com.google.Chrome.app.keep").collect();
        assert_eq!(p, ["com.google.Chrome.app.keep"]);
        let p: Vec<&str> = crate::catalog::bundle_and_parents("x").collect();
        assert_eq!(p, ["x"]);
        // Slack's helper is Slack.
        let w = win(1, "com.tinyspeck.slackmacgap.helper", None, "x", None, None, 0, 5);
        assert_eq!(Catalog::shipped().lookup(&w).map(|e| e.name.as_str()), Some("Slack"));
    }

    /// How sure the project is (0 when the label has none).
    fn pc(l: &Label) -> f64 {
        l.project_confidence().unwrap_or(0.0)
    }

    /// An Unsorted label leaning to Work.
    fn unsorted_work(l: &Label) -> bool {
        l.category == cat::UNSORTED && l.lean() == Some(cat::WORK) && l.project.is_none()
    }

    fn rungs(l: &Label) -> Vec<&str> {
        l.trace.iter().map(|t| t.rung.as_str()).collect()
    }

    /// An engine over the shipped catalog, with no rules.
    fn shipped_engine() -> EngineV3 {
        let base = Engine::new(
            RuleSet { rules: vec![], default_project: Some("Personal".into()) },
            Arc::new(Catalog::shipped()),
            Learner::train(&[]),
            vec!["work".into(), "play".into(), "other".into()],
        );
        let mut e = EngineV3::with_options(base, test_accounts(), test_aliases(), REPOS.iter().map(|s| s.to_string()).collect());
        e.rebuild();
        e
    }

    #[test]
    fn a_browser_title_naming_a_known_site_counts_when_no_address_was_read() {
        let e = shipped_engine();
        let label = |domain: Option<&str>, title: &str| e.label(&win(1, CHROME, domain, title, None, None, 0, 1), None, None);
        // The address is the strong clue: sure.
        let by_address = label(Some("netflix.com"), "Netflix");
        assert_eq!(by_address.category, cat::PLAY);
        assert!(by_address.confidence >= crate::model::Label::SURE);
        // No address, but the title is the site's name, whole or after the browser's separator:
        // the same answer, fairly sure (no Quick check), never sure.
        for t in ["Netflix", "Home - Netflix", "Landman | Netflix", "  netflix "] {
            let l = label(None, t);
            assert_eq!(l.category, cat::PLAY, "{t}: {l:?}");
            assert!(l.confidence >= crate::model::Label::ASK && l.confidence < crate::model::Label::SURE, "{t}: {}", l.confidence);
            assert!(l.why.contains("title names Netflix"), "{t}: {}", l.why);
        }
        // A site's name inside a sentence names nothing.
        let sentence = label(None, "Netflix earnings call notes");
        assert_eq!(sentence.category, cat::UNSORTED, "{sentence:?}");
        // Only browsers: an app whose window happens to be titled like a site keeps its own class.
        let notion = e.label(&win(2, "notion.id", None, "Netflix", None, None, 0, 1), None, None);
        assert_ne!(notion.category, cat::PLAY, "{notion:?}");
        // A count of unread items in front still names the site.
        let yt = label(None, "(3) YouTube");
        assert!(yt.why.contains("title names YouTube"), "{yt:?}");
    }

    #[test]
    fn every_shipped_catalog_entry_has_a_class() {
        let lines = include_str!("../data/catalog.jsonl")
            .lines()
            .filter(|l| !l.trim().is_empty())
            .count();
        let c = Catalog::shipped();
        assert_eq!(
            c.len(),
            lines,
            "an entry failed to parse (a misspelled class?)"
        );
        assert!(
            c.entries().iter().all(|e| e.class.is_some()),
            "an entry has no class"
        );
    }

    #[test]
    fn category_and_project_confidence_are_separate_and_unsure_categories_are_unsorted() {
        let e = engine();
        // Sure Work, unsure project: a lone Glade proposal in the Altavia profile.
        let w = win(1, CHROME, Some("docs.google.com"), "Glade proposal", None, Some("Ghaith (altavia.io)"), 0, 5);
        let l = e.label(&w, None, None);
        assert_eq!(l.category, cat::WORK);
        assert!(l.category_confidence() >= crate::model::Label::SURE, "{l:?}");
        assert!(pc(&l) < crate::model::Label::ASK, "{l:?}");
        // Nothing says what it is: Unsorted, leaning Work, no project, and the trace says why.
        let u = e.label(&win(2, CLAUDE, None, "Thread: x", None, None, 0, 5), None, None);
        assert!(unsorted_work(&u), "{u:?}");
        assert!(u.category_confidence() < crate::model::Label::ASK);
        assert_eq!(u.project_confidence(), None);
        assert_eq!(rungs(&u).last(), Some(&"unsorted"));
        // Quick check asks about both, pre-selects the lean for Unsorted, and never offers Unsorted.
        let ls = vec![
            crate::model::Labeled { window: w.clone(), label: l },
            crate::model::Labeled { window: win(2, CLAUDE, None, "Thread: x", None, None, 10, 5), label: u },
        ];
        let qs = crate::quick_check::questions(&ls, &e.engine, &[], 10, 0.0);
        assert_eq!(qs.len(), 2, "{qs:?}");
        let q = qs.iter().find(|q| q.bundle_id == CLAUDE).unwrap();
        assert_eq!(q.current.category, cat::WORK);
        assert!(qs.iter().all(|q| q.options.iter().all(|o| o.category != cat::UNSORTED)));
        // An edit is never Unsorted, and is sure of both.
        let o = Override { id: "o".into(), start: 0, end: 1, category: "work".into(), project: Some("MyDay".into()), kind: "relabel".into(), note: None };
        let ed = e.label(&win(3, CLAUDE, None, "Thread: x", None, None, 0, 5), Some(&o), None);
        assert_eq!((ed.category_confidence(), ed.project_confidence()), (1.0, Some(1.0)));
    }

    #[test]
    fn unsorted_is_a_builtin_category_nobody_picks() {
        let all = crate::model::builtin_categories();
        assert!(all.iter().any(|c| c.id == cat::UNSORTED && c.builtin));
        assert!(!crate::model::window_categories(&all).iter().any(|c| c == cat::UNSORTED));
    }

    #[test]
    fn rung_1_your_edit_beats_everything_and_is_traced() {
        let e = engine();
        let w = win(
            1,
            CHROME,
            Some("amazon.com"),
            "Cart",
            None,
            Some("Ghaith (altavia.io)"),
            0,
            5,
        );
        let o = Override {
            id: "o".into(),
            start: 0,
            end: 10 * 60_000,
            category: "work".into(),
            project: Some("Glade Software".into()),
            kind: "relabel".into(),
            note: None,
        };
        let l = e.label_all(&[w], &[o], &HashMap::new()).remove(0);
        assert_eq!(
            (
                l.category.as_str(),
                l.project.as_deref(),
                l.source,
                l.confidence
            ),
            ("work", Some("Glade Software"), Source::Edit, 1.0)
        );
        assert_eq!(rungs(&l), ["edit"]);
    }

    #[test]
    fn an_edit_with_a_windows_exact_span_is_bound_to_it_and_the_newest_wins() {
        let e = engine();
        let ws = [
            win(1, CHROME, Some("amazon.com"), "Cart", None, None, 0, 5),
            win(2, CHROME, Some("amazon.com"), "Cart", None, None, 5, 5),
        ];
        let edit = |id: &str, s: i64, en: i64, c: &str| Override {
            id: id.into(),
            start: s * 60_000,
            end: en * 60_000,
            category: c.into(),
            project: None,
            kind: "relabel".into(),
            note: None,
        };
        // A long edit over both, and a newer exact edit for the second window only.
        let edits = [edit("span", 0, 10, "other"), edit("one", 5, 10, "work")];
        let ls = e.label_all(&ws, &edits, &HashMap::new());
        assert_eq!(
            (ls[0].category.as_str(), ls[1].category.as_str()),
            ("other", "work")
        );
        assert!(ls.iter().all(|l| l.source == Source::Edit));
    }

    #[test]
    fn rung_2_a_narrow_rule_beats_a_firm_class() {
        let e = with_rules(engine(), |r| {
            r.insert(
                0,
                rule(
                    "shop title",
                    Conditions {
                        title: Some("work order".into()),
                        ..Default::default()
                    },
                    "work",
                    Some("Tallgrass"),
                    true,
                ),
            )
        });
        let w = win(
            1,
            CHROME,
            Some("amazon.com"),
            "Work order 42",
            None,
            None,
            0,
            5,
        );
        let l = e.label(&w, None, None);
        assert_eq!(
            (l.category.as_str(), l.project.as_deref(), l.source),
            ("work", Some("Tallgrass"), Source::Rule)
        );
        assert!(rungs(&l).contains(&"narrow rule"));
        assert!(l.confidence >= 0.9);
    }

    #[test]
    fn a_narrow_work_rule_is_not_hidden_by_a_more_specific_non_work_rule() {
        let e = with_rules(engine(), |r| {
            r.push(rule(
                "title play",
                Conditions {
                    title: Some("budget".into()),
                    domain: Some("docs.google.com".into()),
                    ..Default::default()
                },
                "play",
                None,
                true,
            ));
            r.push(rule(
                "site glade",
                Conditions {
                    domain: Some("docs.google.com".into()),
                    ..Default::default()
                },
                "work",
                Some("Glade Software"),
                false,
            ));
        });
        let w = win(
            1,
            CHROME,
            Some("docs.google.com"),
            "Plain notes",
            None,
            None,
            0,
            5,
        );
        assert_eq!(
            e.label(&w, None, None).project.as_deref(),
            Some("Glade Software")
        );
        let b = win(
            2,
            CHROME,
            Some("docs.google.com"),
            "Budget",
            None,
            None,
            0,
            5,
        );
        assert_eq!(e.label(&b, None, None).category, "play");
    }

    #[test]
    fn rung_3_an_exact_window_fix_beats_the_class() {
        let w = win(1, CHROME, Some("amazon.com"), "Dish soap", None, None, 0, 5);
        let fix = Fix {
            key: w.key(),
            text: "t".into(),
            category: "work".into(),
            project: Some("MyDay".into()),
            secs: 60.0,
        };
        let e = engine_with(vec![], &[fix]);
        let l = e.label(&w, None, None);
        assert_eq!(
            (l.category.as_str(), l.project.as_deref(), l.source),
            ("work", Some("MyDay"), Source::Learned)
        );
    }

    #[test]
    fn rung_4_a_firm_class_ignores_project_words_and_accounts() {
        let e = engine();
        let w = win(
            1,
            CHROME,
            Some("amazon.com"),
            "Altavia mug",
            None,
            Some("Ghaith (altavia.io)"),
            0,
            5,
        );
        let l = e.label(&w, None, None);
        assert_eq!((l.category.as_str(), l.project.as_deref()), ("play", None));
        assert!(!l.unsure());
        assert!(rungs(&l).contains(&"firm class"));
        let m = win(
            2,
            CHROME,
            Some("meet.google.com"),
            "Meet - abc",
            None,
            Some("Ghaith (altavia.io)"),
            0,
            5,
        );
        assert_eq!(e.label(&m, None, None).category, "work");
        let c = win(
            3,
            "net.whatsapp.WhatsApp",
            None,
            "Selim - WhatsApp video call",
            None,
            None,
            0,
            5,
        );
        assert_eq!(e.label(&c, None, None).category, "play");
    }

    #[test]
    fn rung_5_a_lean_class_is_tipped_to_work_by_a_project_word_repo_or_rule() {
        let e = engine();
        let plain = win(
            1,
            CHROME,
            Some("youtube.com"),
            "Lofi beats",
            None,
            Some("Ghaith (🟡 Personal)"),
            0,
            5,
        );
        assert_eq!(e.label(&plain, None, None).category, "play");
        let alta = win(
            2,
            CHROME,
            Some("youtube.com"),
            "Alta Framework deep dive",
            None,
            Some("Ghaith (🟡 Personal)"),
            0,
            5,
        );
        let l = e.label(&alta, None, None);
        assert_eq!(
            (l.category.as_str(), l.project.as_deref()),
            ("work", Some("Altavia"))
        );
        assert!(rungs(&l).contains(&"lean class tipped to work"));
        let e2 = with_rules(engine(), |r| {
            r.push(rule(
                "yt glade",
                Conditions {
                    domain: Some("youtube.com".into()),
                    title: Some("sprint".into()),
                    ..Default::default()
                },
                "work",
                Some("Glade Software"),
                false,
            ))
        });
        let s = win(
            3,
            CHROME,
            Some("youtube.com"),
            "Sprint demo",
            None,
            None,
            0,
            5,
        );
        assert_eq!(
            e2.label(&s, None, None).project.as_deref(),
            Some("Glade Software")
        );
        let doc = win(
            4,
            CHROME,
            Some("docs.google.com"),
            "Untitled notes",
            None,
            None,
            0,
            5,
        );
        assert_eq!(e.label(&doc, None, None).category, "work");
    }

    #[test]
    fn a_site_rule_that_restates_the_class_does_not_block_a_word_tip() {
        let e = with_rules(engine(), |r| {
            r.insert(
                0,
                rule(
                    "youtube.com",
                    Conditions {
                        domain: Some("youtube.com".into()),
                        ..Default::default()
                    },
                    "play",
                    None,
                    true,
                ),
            )
        });
        let alta = win(
            2,
            CHROME,
            Some("youtube.com"),
            "Alta Framework deep dive",
            None,
            None,
            0,
            5,
        );
        assert_eq!(e.label(&alta, None, None).category, "work");
        let e = with_rules(e, |r| {
            r.insert(
                0,
                rule(
                    "yt work",
                    Conditions {
                        domain: Some("youtube.com".into()),
                        ..Default::default()
                    },
                    "work",
                    Some("Altavia"),
                    true,
                ),
            )
        });
        assert_eq!(
            e.label(
                &win(3, CHROME, Some("youtube.com"), "Lofi", None, None, 0, 5),
                None,
                None
            )
            .category,
            "work"
        );
    }

    #[test]
    fn a_direct_app_rule_on_an_app_the_catalog_does_not_know_is_narrow() {
        let keep = "com.google.Chrome.app.keep";
        let e = with_rules(engine(), |r| {
            r.push(rule(
                "Google Keep",
                Conditions {
                    app: Some(keep.into()),
                    ..Default::default()
                },
                "work",
                Some("Personal"),
                false,
            ))
        });
        let w = win(1, keep, None, "Notes", None, None, 0, 5);
        let l = e.label(&w, None, None);
        // The rule names only the catch-all project, which never says Work: Unsorted, leaning Work.
        assert!(unsorted_work(&l), "{l:?}");
        assert!(
            rungs(&l).contains(&"project: narrow rule"),
            "{:?}",
            rungs(&l)
        );
    }

    #[test]
    fn rung_6_a_broad_rule_is_only_a_default() {
        let e = with_rules(engine(), |r| {
            r.push(rule(
                "chrome all",
                Conditions {
                    app: Some(CHROME.into()),
                    ..Default::default()
                },
                "other",
                None,
                true,
            ))
        });
        let w = win(
            1,
            CHROME,
            Some("example.org"),
            "Something",
            None,
            None,
            0,
            5,
        );
        let l = e.label(&w, None, None);
        assert_eq!(l.category, "other");
        assert!(rungs(&l).contains(&"broad rule"));
        assert_eq!(
            e.label(
                &win(2, CHROME, Some("amazon.com"), "Home", None, None, 0, 5),
                None,
                None
            )
            .category,
            "play"
        );
    }

    #[test]
    fn broad_rules_are_sorted_by_specificity_then_newest_and_account_rules_count() {
        let account_rule = rule(
            "claude acct",
            Conditions {
                app: Some(CLAUDE.into()),
                account: Some("Personal".into()),
                ..Default::default()
            },
            "play",
            None,
            true,
        );
        let e = with_rules(engine(), |r| {
            r.push(rule(
                "any chrome",
                Conditions {
                    app: Some(CHROME.into()),
                    ..Default::default()
                },
                "other",
                None,
                true,
            ));
            r.push(rule(
                "any chrome newer",
                Conditions {
                    app: Some(CHROME.into()),
                    ..Default::default()
                },
                "play",
                None,
                true,
            ));
            r.push(account_rule.clone());
        });
        // Two equally broad rules: the first in the list (newest) wins.
        let w = win(
            1,
            CHROME,
            Some("example.org"),
            "Something",
            None,
            None,
            0,
            5,
        );
        assert_eq!(e.label(&w, None, None).category, "other");
        // An app plus account rule that sets a category is not ignored.
        let c = win(2, "x.unknown.app", None, "t", None, None, 0, 5);
        assert!(e.label(&c, None, None).unsure());
        let cl = win(
            3,
            CLAUDE,
            None,
            "Thread: nothing",
            None,
            Some("Personal"),
            0,
            5,
        );
        let l = e.label(&cl, None, None);
        assert!(rungs(&l).contains(&"broad rule"), "{:?}", rungs(&l));
    }

    #[test]
    fn rungs_7_and_8_classifier_then_ai_then_unsure() {
        let w = win(
            1,
            CHROME,
            Some("example.org"),
            "Something",
            None,
            None,
            0,
            5,
        );
        let e = engine();
        let l = e.label(&w, None, None);
        assert!(l.unsure());
        assert!(rungs(&l).contains(&"unsure"));
        assert!(l
            .trace
            .iter()
            .any(|t| t.rung == "unsure" && t.verdict == "unsure"));
        let ai = Label {
            category: "other".into(),
            project: None,
            confidence: 0.9,
            source: Source::Ai,
            why: "Qwen".into(),
            model: Some("q".into()),
            trace: vec![],
            split: None,
        };
        // Only the stored local AI guesses: nothing real behind it, so it can't tell.
        let l = e.label(&w, None, Some(&ai));
        assert_eq!((l.source, l.project.clone()), (Source::Default, None));
        assert!(l.unsure());
        assert!(l.why.starts_with("Can't tell"), "{}", l.why);
        let a = win(2, CHROME, Some("amazon.com"), "Home", None, None, 0, 5);
        let work_ai = Label {
            category: "work".into(),
            ..ai.clone()
        };
        assert_eq!(e.label(&a, None, Some(&work_ai)).category, "play");
        let mut fixes: Vec<Fix> = (0..12)
            .map(|i| Fix {
                key: format!("k{i}"),
                text: "app=com.google.Chrome dom=example.org acct= fold= h=0 wd=wd | Something"
                    .into(),
                category: "other".into(),
                project: None,
                secs: 600.0,
            })
            .collect();
        fixes.extend((0..12).map(|i| Fix {
            key: format!("w{i}"),
            text: "app=com.apple.dt.Xcode dom= acct= fold=app h=4 wd=wd | Project".into(),
            category: "work".into(),
            project: Some("MyDay".into()),
            secs: 600.0,
        }));
        let l = engine_with(vec![], &fixes).label(&w, None, None);
        assert!(rungs(&l).contains(&"classifier"), "{:?}", rungs(&l));
        assert!(l.unsure() && l.why.starts_with("Can't tell"), "{}", l.why);
    }

    #[test]
    fn only_the_classifier_and_ai_guess_is_cant_tell_no_project() {
        // The Vorssaint case: unknown app, no title, no site, no account.
        let mut fixes: Vec<Fix> = (0..40)
            .map(|i| Fix {
                key: format!("v{i}"),
                text: "app=com.vorssaint.app dom= acct= fold= h=0 wd=wd | ".into(),
                category: "work".into(),
                project: Some("MyDay".into()),
                secs: 600.0,
            })
            .collect();
        fixes.extend((0..10).map(|i| Fix {
            key: format!("o{i}"),
            text: "app=com.apple.dt.Xcode dom= acct= fold=app h=4 wd=wd | Project".into(),
            category: "other".into(),
            project: None,
            secs: 600.0,
        }));
        let e = engine_with(vec![], &fixes);
        let mut w = win(1, "com.vorssaint.app", None, "", None, None, 0, 5);
        w.app_name = "Vorssaint".into();
        let ai = Label {
            category: "work".into(),
            project: Some("MyDay".into()),
            confidence: 0.9,
            source: Source::Ai,
            why: "Qwen".into(),
            model: Some("q".into()),
            trace: vec![],
            split: None,
        };
        for a in [None, Some(&ai)] {
            let l = e.label(&w, None, a);
            assert_eq!(l.project, None);
            assert!(l.unsure());
            assert!(l.why.starts_with("Can't tell"), "{}", l.why);
            assert!(
                rungs(&l).contains(&"classifier") || a.is_some(),
                "{:?}",
                rungs(&l)
            );
        }
        // Your edit still speaks.
        let o = Override {
            id: "o".into(),
            start: 0,
            end: 10 * 60_000,
            category: "work".into(),
            project: Some("MyDay".into()),
            kind: "relabel".into(),
            note: None,
        };
        let l = e.label_all(&[w], &[o], &HashMap::new()).remove(0);
        assert_eq!(l.project.as_deref(), Some("MyDay"));
        assert!(!l.unsure());
    }

    #[test]
    fn project_rung_8_the_classifier_names_a_project_when_nothing_above_speaks() {
        let text =
            |t: &str| format!("app=com.google.Chrome dom=github.com acct= fold= h=0 wd=wd | {t}");
        let mut fixes: Vec<Fix> = (0..10)
            .map(|i| Fix {
                key: format!("a{i}"),
                text: text("pull request review"),
                category: "work".into(),
                project: Some("MyDay".into()),
                secs: 600.0,
            })
            .collect();
        fixes.extend((0..10).map(|i| Fix {
            key: format!("b{i}"),
            text: "app=com.apple.dt.Xcode dom= acct= fold=zzz h=5 wd=we | build".into(),
            category: "work".into(),
            project: Some("Glade Software".into()),
            secs: 600.0,
        }));
        let e = engine_with(vec![], &fixes);
        let w = win(
            1,
            CHROME,
            Some("github.com"),
            "pull request review",
            None,
            None,
            0,
            5,
        );
        let l = e.label(&w, None, None);
        // The classifier is a weak hint: it never names a project, and the label is not fairly sure.
        assert_eq!(l.project, None);
        assert!(pc(&l) < 0.6, "{}", pc(&l));
        assert!(
            rungs(&l).contains(&"project: classifier"),
            "{:?}",
            rungs(&l)
        );
    }

    #[test]
    fn the_catch_all_is_never_sure_by_itself() {
        // GitHub is a Firm building class (work), but nothing names a project: the catch-all fills
        // the project, at most fairly sure.
        let w = win(1, CHROME, Some("github.com"), "Notes", None, None, 0, 5);
        let l = engine().label(&w, None, None);
        assert_eq!(l.category, "work");
        assert!(rungs(&l).contains(&"project: catch-all"), "{:?}", rungs(&l));
        assert!(pc(&l) < crate::model::Label::SURE, "{}", pc(&l));
        // Work itself is sure: GitHub is a Firm building site.
        assert!(!l.unsure(), "{}", l.confidence);
    }

    #[test]
    fn project_rung_4_a_dedicated_account_names_the_project() {
        let e = engine();
        let s = win(
            1,
            SLACK,
            None,
            "#general - Tallgrass - Slack",
            None,
            Some("Tallgrass"),
            0,
            5,
        );
        let l = e.label(&s, None, None);
        assert_eq!(
            (l.category.as_str(), l.project.as_deref()),
            ("work", Some("Tallgrass"))
        );
        assert!(!l.unsure());
        let c = win(
            2,
            CLAUDE,
            None,
            "Thread: Plan",
            None,
            Some("Personal"),
            0,
            5,
        );
        // A Claude thread in a mixed account with nothing about it: Unsorted, leaning Work.
        assert!(unsorted_work(&e.label(&c, None, None)), "{:?}", e.label(&c, None, None));
        let m = win(
            3,
            CLAUDE,
            None,
            "Thread: x",
            Some("MyDay"),
            Some("Altavia"),
            0,
            5,
        );
        let l = e.label(&m, None, None);
        assert_eq!(l.project.as_deref(), Some("MyDay"));
        assert!(!rungs(&l).contains(&"conflict"));
    }

    #[test]
    fn project_rungs_5_6_7_repo_words_and_claude_project() {
        let e = engine();
        let l = e.label(
            &win(
                1,
                CHROME,
                Some("localhost:4322"),
                "Home",
                Some("/Users/x/code/Personal/glade-website/src"),
                Some("Ghaith (🟡 Personal)"),
                0,
                5,
            ),
            None,
            None,
        );
        assert_eq!(
            (l.category.as_str(), l.project.as_deref()),
            ("work", Some("Glade Software"))
        );
        assert!(rungs(&l).contains(&"project: repo"));
        let g = win(
            2,
            CHROME,
            Some("docs.google.com"),
            "Glade pricing",
            None,
            None,
            0,
            5,
        );
        assert_eq!(
            e.label(&g, None, None).project.as_deref(),
            Some("Glade Software")
        );
        let two = win(
            3,
            CHROME,
            Some("docs.google.com"),
            "Glade vs MyDay",
            None,
            None,
            0,
            5,
        );
        assert_eq!(
            e.label(&two, None, None).project.as_deref(),
            Some("Personal")
        );
        let part = win(
            4,
            CHROME,
            Some("docs.google.com"),
            "Gladeville",
            None,
            None,
            0,
            5,
        );
        assert_eq!(
            e.label(&part, None, None).project.as_deref(),
            Some("Personal")
        );
        let t = win(
            5,
            CLAUDE,
            None,
            "Thread: Design the master classification model",
            Some("MyDay"),
            Some("Personal"),
            0,
            5,
        );
        assert_eq!(e.label(&t, None, None).project.as_deref(), Some("MyDay"));
        let all = vec![
            win(
                6,
                CLAUDE,
                None,
                "Thread: x",
                Some("MyDay"),
                Some("Personal"),
                0,
                5,
            ),
            win(7, CLAUDE, None, "Thread: y", None, Some("Personal"), 6, 5),
        ];
        let ls = e.label_all(&all, &[], &HashMap::new());
        assert_eq!(ls[1].project.as_deref(), Some("MyDay"));
        assert!(ls[1].unsure());
    }

    #[test]
    fn a_sites_own_domain_naming_a_project_counts_as_project_words() {
        let e = engine();
        let w = win(
            1,
            CHROME,
            Some("altavia.io"),
            "Event sourcing in practice",
            None,
            Some("Ghaith (🟡 Personal)"),
            0,
            5,
        );
        let l = e.label(&w, None, None);
        assert_eq!(l.project.as_deref(), Some("Altavia"), "{:?}", rungs(&l));
    }

    #[test]
    fn neighbour_claude_windows_beat_the_classifier() {
        let mut fixes: Vec<Fix> = (0..10).map(|i| Fix { key: format!("a{i}"), text: "app=com.anthropic.claudefordesktop dom= acct=personal fold= h=0 wd=wd | Thread: y".into(), category: "work".into(), project: Some("Glade Software".into()), secs: 600.0 }).collect();
        fixes.extend((0..10).map(|i| Fix {
            key: format!("b{i}"),
            text: "app=x dom= acct= fold=zzz h=5 wd=we | build".into(),
            category: "work".into(),
            project: Some("Pinecrest".into()),
            secs: 600.0,
        }));
        let e = engine_with(default_rules(), &fixes);
        let all = vec![
            win(
                1,
                CLAUDE,
                None,
                "Thread: x",
                Some("MyDay"),
                Some("Personal"),
                0,
                5,
            ),
            win(2, CLAUDE, None, "Thread: y", None, Some("Personal"), 6, 5),
        ];
        let ls = e.label_all(&all, &[], &HashMap::new());
        assert_eq!(ls[1].project.as_deref(), Some("MyDay"));
        assert!(rungs(&ls[1]).contains(&"project: neighbours"));
    }

    #[test]
    fn domain_words_drop_www_the_tld_and_product_prefixes() {
        assert_eq!(domain_words("trymyday.com"), "trymyday myday");
        assert_eq!(domain_words("www.getfernhill.app"), "getfernhill fernhill");
        assert_eq!(domain_words("tallgrasshq.co.uk"), "tallgrasshq tallgrass");
        assert_eq!(domain_words("glade-software.com"), "glade software");
        // What is left after a prefix must be 4 letters or more.
        assert_eq!(domain_words("getday.com"), "getday");
        assert_eq!(domain_words("localhost:1477"), "localhost");
    }

    #[test]
    fn a_project_name_in_the_domain_is_as_strong_as_in_the_title() {
        let e = engine();
        for (d, p) in [
            ("trymyday.com", "MyDay"),
            ("www.gettallgrass.app", "Tallgrass"),
            ("gladesoftware.com", "Glade Software"),
            ("pinecresthq.com", "Pinecrest"),
        ] {
            let w = win(1, CHROME, Some(d), "Home", None, None, 0, 5);
            let o = e.evidence(&w, Class::Open).title_words;
            assert_eq!(o.as_ref().map(|o| o.verdict.as_str()), Some(p), "{d}");
            let l = e.label(&w, None, None);
            assert_eq!(l.category, cat::WORK, "{d}: {l:?}");
            assert_eq!(l.project.as_deref(), Some(p), "{d}: {l:?}");
        }
    }

    #[test]
    fn a_domain_names_a_project_only_by_a_whole_word() {
        let mut e = engine();
        // Short names never match, not even whole.
        e.engine.project_names.push("Day".into());
        e.rebuild();
        for d in ["today.com", "getday.com", "day.com", "mydayz.com", "notmyday.com", "trymydays.io", "tallgrassy.com"] {
            let w = win(1, CHROME, Some(d), "Home", None, None, 0, 5);
            assert!(e.evidence(&w, Class::Open).title_words.is_none(), "{d}");
        }
    }

    #[test]
    fn a_domain_naming_two_projects_names_none() {
        let e = engine();
        let w = win(1, CHROME, Some("altavia-tallgrass.com"), "Home", None, None, 0, 5);
        assert!(e.evidence(&w, Class::Open).title_words.is_none());
    }

    #[test]
    fn a_title_equal_to_the_app_name_carries_no_words() {
        let mut e = engine();
        e.engine.project_names.push("WhatsApp".into());
        e.rebuild();
        let w = win(
            1,
            "net.whatsapp.WhatsApp",
            None,
            "WhatsApp",
            None,
            None,
            0,
            5,
        );
        assert!(e.evidence(&w, Class::Messaging).title_words.is_none());
        let l = e.label(&w, None, None);
        assert_eq!(l.category, "play");
        assert_eq!(l.project, None);
    }

    #[test]
    fn words_of_fewer_than_four_letters_never_count_even_with_accents() {
        let mut e = engine();
        e.engine.project_names.push("Été".into());
        e.rebuild();
        assert_eq!(e.project_words("Été 2026"), None);
    }

    #[test]
    fn project_rungs_9_10_broad_rule_mixed_hint_never_the_default() {
        let e = engine();
        let w = win(
            1,
            CHROME,
            Some("github.com"),
            "pull request",
            Some("/Users/x/code/Personal/Other"),
            Some("Ghaith (🟡 Personal)"),
            0,
            5,
        );
        let l = e.label(&w, None, None);
        // A repo no project names, under the folder rule "Personal": the folder's project, sure.
        assert_eq!(l.project.as_deref(), Some("Personal"));
        assert!(!l.unsure(), "{}", l.confidence);
        let n = win(
            2,
            CHROME,
            Some("github.com"),
            "pull request",
            None,
            Some("Ghaith (🟡 Personal)"),
            0,
            5,
        );
        let l = e.label(&n, None, None);
        // No signal at all: the catch-all, at the lowest rung, and the label is not unsure for it.
        assert_eq!(
            (l.category.as_str(), l.project.as_deref()),
            ("work", Some("Personal"))
        );
        assert!(rungs(&l).contains(&"project: catch-all"));
        let e2 = with_rules(engine(), |r| {
            r.push(rule(
                "claude personal",
                Conditions {
                    app: Some(CLAUDE.into()),
                    account: Some("Personal".into()),
                    ..Default::default()
                },
                "work",
                Some("MyDay"),
                false,
            ))
        });
        let c = win(3, CLAUDE, None, "Thread: x", None, Some("Personal"), 0, 5);
        let l = e2.label(&c, None, None);
        // A rule on a mixed account only hints at a project: the category stays Unsorted.
        assert!(unsorted_work(&l), "{l:?}");
        assert!(rungs(&l).contains(&"project: mixed account hint"));
    }

    #[test]
    fn an_unknown_account_counts_as_mixed_and_is_reported() {
        let e = with_rules(engine(), |r| {
            r.push(rule(
                "claude acct",
                Conditions {
                    app: Some(CLAUDE.into()),
                    account: Some("Newcomer".into()),
                    ..Default::default()
                },
                "work",
                Some("MyDay"),
                false,
            ))
        });
        let w = win(1, CLAUDE, None, "Thread: x", None, Some("Newcomer"), 0, 5);
        let l = e.label(&w, None, None);
        // An account rule on a mixed account is a project hint, not a category: Unsorted.
        assert!(unsorted_work(&l), "{l:?}");
        assert_eq!(
            e.unknown_accounts(&[
                w.clone(),
                win(2, CLAUDE, None, "t", None, Some("Personal"), 0, 1)
            ]),
            vec![(CLAUDE.to_string(), "newcomer".to_string())]
        );
    }

    #[test]
    fn a_notion_workspace_mapped_dedicated_decides_the_project() {
        // Deck 2 cards like "Website notes" carried no workspace; with one, the mapping decides.
        let mut e = engine();
        e.accounts.list.push(Account {
            bundle_id: NOTION.into(),
            pattern: "acme studio".into(),
            exact: true,
            dedicated: Some("Acme Studio".into()),
        });
        e.engine.project_names.push("Acme Studio".into());
        e.rebuild();
        let with = win(1, NOTION, None, "Website notes", None, Some("Acme Studio"), 0, 5);
        let l = e.label(&with, None, None);
        assert_eq!(l.project.as_deref(), Some("Acme Studio"), "{l:?}");
        let without = win(2, NOTION, None, "Website notes", None, None, 0, 5);
        assert_ne!(e.label(&without, None, None).project.as_deref(), Some("Acme Studio"));
        // A workspace nobody has mapped yet is reported once, to be asked about.
        let other = win(3, NOTION, None, "Notes", None, Some("Side Hustle"), 0, 5);
        assert_eq!(e.unknown_accounts(&[with, other]), vec![(NOTION.to_string(), "side hustle".to_string())]);
    }

    #[test]
    fn conflict_glade_localhost_in_the_altavia_profile_amid_glade_work_is_glade() {
        let e = engine();
        let all = vec![
            win(
                1,
                CLAUDE,
                None,
                "Thread: pricing",
                Some("Glade"),
                Some("Personal"),
                0,
                10,
            ),
            win(
                2,
                CHROME,
                Some("localhost:4322"),
                "Home",
                Some("/Users/x/code/Personal/glade-website"),
                Some("Ghaith (altavia.io)"),
                10,
                5,
            ),
            win(
                3,
                CHROME,
                Some("docs.google.com"),
                "Glade launch plan",
                None,
                Some("Ghaith (🟡 Personal)"),
                15,
                10,
            ),
        ];
        let ls = e.label_all(&all, &[], &HashMap::new());
        let l = &ls[1];
        assert_eq!(
            (l.category.as_str(), l.project.as_deref()),
            ("work", Some("Glade Software"))
        );
        // The repo is known (glade-website), so it wins outright and is sure: no conflict logic.
        assert!(!rungs(l).contains(&"conflict"));
        assert!(rungs(l).contains(&"project: repo"));
        assert!(!l.unsure(), "{}", l.confidence);
    }

    #[test]
    fn conflict_a_lone_glade_proposal_in_the_altavia_profile_is_altavia_unsure() {
        let e = engine();
        let all = vec![win(
            1,
            CHROME,
            Some("docs.google.com"),
            "Glade proposal",
            None,
            Some("Ghaith (altavia.io)"),
            0,
            10,
        )];
        let l = e.label_all(&all, &[], &HashMap::new()).remove(0);
        assert_eq!(
            (l.category.as_str(), l.project.as_deref()),
            ("work", Some("Altavia"))
        );
        assert!(rungs(&l).contains(&"conflict"));
        // The project is unsure; Work itself is not.
        assert!(pc(&l) < 0.6);
        assert!(!l.unsure(), "{}", l.confidence);
    }

    #[test]
    fn no_conflict_when_other_evidence_agrees_with_the_account() {
        let e = engine();
        // The title says Glade, but the Claude project and the account both say Altavia.
        let w = win(
            1,
            CLAUDE,
            None,
            "Thread: Glade pricing",
            Some("Altavia"),
            Some("Altavia"),
            0,
            5,
        );
        let l = e.label(&w, None, None);
        assert_eq!(l.project.as_deref(), Some("Altavia"));
        assert!(!rungs(&l).contains(&"conflict"), "{:?}", rungs(&l));
    }

    #[test]
    fn personal_never_raises_a_conflict() {
        let e = engine();
        let w = win(
            1,
            CHROME,
            Some("docs.google.com"),
            "Personal budget",
            None,
            Some("Ghaith (altavia.io)"),
            0,
            10,
        );
        let l = e.label(&w, None, None);
        assert_eq!(l.project.as_deref(), Some("Altavia"));
        assert!(!rungs(&l).contains(&"conflict"));
        assert!(!l.unsure());
    }

    #[test]
    fn asking_ai_class_comes_from_the_chat_title_unless_it_names_a_project() {
        let e = engine();
        let w = win(
            1,
            CHROME,
            Some("chatgpt.com"),
            "Half Marathon Heart Rate",
            None,
            Some("Ghaith (🟡 Personal)"),
            0,
            5,
        );
        let l = e.label(&w, None, None);
        assert_eq!((l.category.as_str(), l.project.as_deref()), ("play", None));
        assert_eq!(e.class_of(&w).0, Class::Fitness);
        let plain = win(
            2,
            CHROME,
            Some("chatgpt.com"),
            "Quick question",
            None,
            Some("Ghaith (🟡 Personal)"),
            0,
            5,
        );
        assert!(e.label(&plain, None, None).unsure());
        let g = win(
            3,
            CHROME,
            Some("chatgpt.com"),
            "Tallgrass rate negotiation",
            None,
            Some("Ghaith (🟡 Personal)"),
            0,
            5,
        );
        assert_eq!(e.label(&g, None, None).project.as_deref(), Some("Tallgrass"));
        // A life word beside a project word does not turn the chat into life.
        let both = win(
            4,
            CHROME,
            Some("chatgpt.com"),
            "Glade gym booking flow",
            None,
            Some("Ghaith (🟡 Personal)"),
            0,
            5,
        );
        assert_eq!(e.class_of(&both).0, Class::AskingAi);
        // Ambiguous words do not either.
        let ftp = win(
            5,
            CHROME,
            Some("chatgpt.com"),
            "FTP deploy script",
            None,
            None,
            0,
            5,
        );
        assert_eq!(e.class_of(&ftp).0, Class::AskingAi);
    }

    #[test]
    fn an_untitled_page_in_a_making_app_is_not_a_new_tab() {
        let e = engine();
        let w = win(1, "notion.id", None, "Untitled", None, None, 0, 5);
        assert_eq!(e.class_of(&w).0, Class::Making);
        let t = win(2, CHROME, None, "New Tab", None, None, 0, 5);
        assert_eq!(e.class_of(&t).0, Class::Supporting);
    }

    #[test]
    fn fitness_sites_are_play_even_when_the_catalog_does_not_know_them() {
        let e = engine();
        let mut w = win(
            1,
            "com.google.Chrome.app.meneleei",
            None,
            "Activities",
            None,
            None,
            0,
            5,
        );
        w.app_name = "Intervals.icu".into();
        let l = e.label(&w, None, None);
        assert_eq!(l.category, "play");
        assert!(!l.unsure());
    }

    #[test]
    fn supporting_apps_inherit_the_work_around_them() {
        let e = engine();
        let all = vec![
            win(
                1,
                CLAUDE,
                None,
                "Thread: x",
                Some("MyDay"),
                Some("Personal"),
                0,
                5,
            ),
            win(
                2,
                "com.1password.1password",
                None,
                "1Password",
                None,
                None,
                5,
                1,
            ),
            win(
                3,
                CLAUDE,
                None,
                "Thread: y",
                Some("MyDay"),
                Some("Personal"),
                6,
                5,
            ),
            win(
                4,
                "com.1password.1password",
                None,
                "1Password",
                None,
                None,
                300,
                1,
            ),
        ];
        let ls = e.label_all(&all, &[], &HashMap::new());
        assert_eq!(
            (ls[1].category.as_str(), ls[1].project.as_deref()),
            ("work", Some("MyDay"))
        );
        // An inherited label is at most fairly sure.
        assert!(
            ls[1].confidence >= 0.6 && ls[1].unsure(),
            "{}",
            ls[1].confidence
        );
        assert!(rungs(&ls[1]).contains(&"inherit"));
        assert!(rungs(&ls[1]).contains(&"class"), "the class step is kept");
        assert!(
            rungs(&ls[1]).contains(&"project: claude project"),
            "the neighbour's reasons are kept"
        );
        assert!(ls[3].unsure());
    }

    fn ocr(mut w: Window, text: &str) -> Window {
        w.screen_text = Some(text.into());
        w
    }

    #[test]
    fn screen_text_is_never_read_for_chats_and_never_tips_a_window_to_work() {
        let e = engine();
        // A WhatsApp chat whose text names a project stays play.
        let chat = ocr(
            win(1, "net.whatsapp.WhatsApp", None, "Selim", None, None, 0, 5),
            "see you at the Altavia offsite",
        );
        assert_eq!(e.label(&chat, None, None).category, "play");
        // A torrent site or a map page (Open) is not tipped to work by what is on screen.
        let maps = ocr(
            win(
                2,
                CHROME,
                Some("maps.example.org"),
                "Restaurant",
                None,
                Some("Ghaith (🟡 Personal)"),
                0,
                5,
            ),
            "Altavia Altavia",
        );
        let l = e.label(&maps, None, None);
        assert!(l.unsure(), "{:?}", rungs(&l));
    }

    #[test]
    fn screen_words_in_a_mixed_account_need_the_work_around_them_to_agree() {
        let e = engine();
        let mine = |id, min| {
            ocr(
                win(
                    id,
                    CLAUDE,
                    None,
                    "Thread: x",
                    None,
                    Some("Personal"),
                    min,
                    5,
                ),
                "the Glade pricing page",
            )
        };
        // Alone: no project.
        let alone = e.label(&mine(1, 0), None, None);
        assert!(unsorted_work(&alone), "{alone:?}");
        assert!(rungs(&alone).contains(&"project: catch-all"));
        // With Glade work around it: Glade.
        let all = vec![
            win(
                2,
                CLAUDE,
                None,
                "Thread: y",
                Some("Glade"),
                Some("Personal"),
                0,
                10,
            ),
            mine(3, 10),
        ];
        let ls = e.label_all(&all, &[], &HashMap::new());
        assert_eq!(ls[1].project.as_deref(), Some("Glade Software"));
    }

    #[test]
    fn accounts_data_and_claude_uuid_rules() {
        let a = test_accounts();
        let w = win(1, CLAUDE, None, "x", None, Some("Altavia"), 0, 1);
        assert_eq!(
            a.find(&w).and_then(|x| x.dedicated.clone()).as_deref(),
            Some("Altavia")
        );
        let p = win(
            2,
            CHROME,
            None,
            "x",
            None,
            Some("Ghaith (🟡 Personal)"),
            0,
            1,
        );
        assert!(a.find(&p).is_some_and(|x| x.dedicated.is_none()));
        let unknown = win(3, CHROME, None, "x", None, Some("Somebody Else"), 0, 1);
        assert!(a.find(&unknown).is_none());
        // A dedicated profile beats a mixed fragment of the same name.
        let both = win(
            4,
            CHROME,
            None,
            "x",
            None,
            Some("Ghaith (tallgrass.com personal)"),
            0,
            1,
        );
        assert_eq!(
            a.find(&both).and_then(|x| x.dedicated.clone()).as_deref(),
            Some("Tallgrass")
        );
        let rs = RuleSet {
            rules: vec![rule(
                "c8",
                Conditions {
                    app: Some(CLAUDE.into()),
                    account: Some("0000aaaa-1111".into()),
                    ..Default::default()
                },
                "work",
                Some("Altavia"),
                false,
            )],
            default_project: None,
        };
        let names: HashMap<String, String> =
            [("0000aaaa-1111".to_string(), "Altavia".to_string())].into();
        let fixed = with_account_names(rs.clone(), &names);
        assert_eq!(fixed.rules[0].when.account.as_deref(), Some("Altavia"));
        assert_eq!(rs.rules[0].when.account.as_deref(), Some("0000aaaa-1111"));
        assert!(fixed.rules[0].when.matches(&Facts::of(&w)));
    }

    #[test]
    fn confidence_agreeing_independent_rungs_raise_it() {
        let e = engine();
        let alone = win(
            1,
            CHROME,
            Some("docs.google.com"),
            "Plan",
            None,
            Some("Ghaith (altavia.io)"),
            0,
            5,
        );
        let both = win(
            2,
            CHROME,
            Some("docs.google.com"),
            "Altavia plan",
            None,
            Some("Ghaith (altavia.io)"),
            0,
            5,
        );
        assert!(e.label(&both, None, None).confidence > e.label(&alone, None, None).confidence);
        // A Claude project rule and the Claude project it names are the same evidence: no raise.
        let one = win(3, CLAUDE, None, "Thread: x", Some("MyDay"), None, 0, 5);
        let l = e.label(&one, None, None);
        assert!((pc(&l) - conf::NARROW_RULE).abs() < 1e-9, "{}", pc(&l));
    }

    #[test]
    fn a_strong_disagreeing_rung_caps_the_label_even_after_agreement() {
        let e = engine();
        // Title says Glade (0.85), the Claude project says MyDay (0.85): the title decides, capped.
        let w = win(
            1,
            CLAUDE,
            None,
            "Thread: Glade pricing",
            Some("MyDay"),
            None,
            0,
            5,
        );
        let e = with_rules(e, |r| r.retain(|x| x.id != "claude myday"));
        let l = e.label(&w, None, None);
        assert_eq!(l.project.as_deref(), Some("Glade Software"));
        assert!(pc(&l) <= conf::DISAGREE_CAP + 1e-9, "{}", pc(&l));
        // Your own rule is never capped.
        let own = engine().label(
            &win(
                2,
                CLAUDE,
                None,
                "Thread: Glade pricing",
                Some("MyDay"),
                None,
                0,
                5,
            ),
            None,
            None,
        );
        assert!(own.confidence >= 0.9, "{}", own.confidence);
    }

    #[test]
    fn the_old_label_loads_without_a_trace() {
        let l: Label = serde_json::from_str(
            r#"{"category":"work","project":null,"confidence":0.9,"source":"catalog","why":"x"}"#,
        )
        .unwrap();
        assert!(l.trace.is_empty());
    }

    #[test]
    fn many_windows_label_in_linear_time() {
        let e = engine();
        let ws: Vec<Window> = (0..6000)
            .map(|i| {
                if i % 3 == 0 {
                    win(
                        i,
                        "com.1password.1password",
                        None,
                        "1Password",
                        None,
                        None,
                        i * 2,
                        1,
                    )
                } else {
                    win(
                        i,
                        CLAUDE,
                        None,
                        "Thread: x",
                        Some("MyDay"),
                        Some("Personal"),
                        i * 2,
                        1,
                    )
                }
            })
            .collect();
        let t = std::time::Instant::now();
        let ls = e.label_all(&ws, &[], &HashMap::new());
        assert_eq!(ls.len(), 6000);
        assert!(t.elapsed().as_secs_f64() < 5.0, "{:?}", t.elapsed());
    }

    // ---- round 2b ----------------------------------------------------------------------

    const MYDAY_REPO: &str = "/Users/x/code/Personal/Myday";

    /// The test engine with extra repo roots known.
    fn engine_with_repos(extra: &[&str], projects: &[&str]) -> EngineV3 {
        let mut e = engine();
        e.repo_roots.extend(extra.iter().map(|s| s.to_string()));
        e.engine
            .project_names
            .extend(projects.iter().map(|s| s.to_string()));
        e.rebuild();
        e
    }

    fn project_rungs(l: &Label) -> Vec<&str> {
        l.trace
            .iter()
            .filter(|t| t.rung.starts_with("project: "))
            .map(|t| t.rung.as_str())
            .collect()
    }

    #[test]
    fn claude_code_in_the_myday_repo_under_the_altavia_account_is_myday_and_sure() {
        let e = engine_with_repos(&[MYDAY_REPO], &[]);
        let w = win(
            1,
            CLAUDE,
            None,
            "Thread: fix the matcher",
            Some(&format!("{MYDAY_REPO}/src-tauri")),
            Some("Altavia"),
            0,
            10,
        );
        let l = e.label(&w, None, None);
        assert_eq!(
            (l.category.as_str(), l.project.as_deref()),
            ("work", Some("MyDay"))
        );
        assert!(!l.unsure(), "{}", l.confidence);
        // The repo rung is the first project rung, above the dedicated account.
        assert_eq!(project_rungs(&l)[0], "project: repo");
        assert!(rungs(&l).contains(&"project: dedicated account"));
        assert!(!rungs(&l).contains(&"conflict"));
    }

    #[test]
    fn a_manual_override_beats_the_repo_even_when_the_repo_name_is_a_project() {
        let e = engine_with_repos(&["/Users/x/code/Personal/Genesis"], &["Genesis"]);
        let w = win(
            1,
            CLAUDE,
            None,
            "Thread: x",
            Some("/Users/x/code/Personal/Genesis/src"),
            None,
            0,
            10,
        );
        let l = e.label(&w, None, None);
        assert_eq!(l.project.as_deref(), Some("Genesis"), "the repo name maps");
        // Your edit says another project.
        let o = Override {
            id: "o".into(),
            start: 0,
            end: 10 * 60_000,
            category: "work".into(),
            project: Some("Tallgrass".into()),
            kind: "relabel".into(),
            note: None,
        };
        let l = e.label_all(&[w.clone()], &[o], &HashMap::new()).remove(0);
        assert_eq!(l.project.as_deref(), Some("Tallgrass"));
        // A narrow rule naming a project beats it too.
        let e2 = with_rules(
            engine_with_repos(&["/Users/x/code/Personal/Genesis"], &["Genesis"]),
            |r| {
                r.push(rule(
                    "dev port",
                    Conditions {
                        domain: Some("localhost:5173".into()),
                        ..Default::default()
                    },
                    "work",
                    Some("Tallgrass"),
                    true,
                ))
            },
        );
        let d = win(
            2,
            CHROME,
            Some("localhost:5173"),
            "App",
            Some("/Users/x/code/Personal/Genesis"),
            None,
            0,
            5,
        );
        assert_eq!(e2.label(&d, None, None).project.as_deref(), Some("Tallgrass"));
    }

    #[test]
    fn a_known_repo_beats_the_dedicated_account_and_the_project_words() {
        let e = engine_with_repos(&[MYDAY_REPO], &[]);
        let w = win(
            1,
            CHROME,
            Some("docs.google.com"),
            "Glade pricing",
            Some(MYDAY_REPO),
            Some("Ghaith (altavia.io)"),
            0,
            5,
        );
        let l = e.label(&w, None, None);
        assert_eq!(l.project.as_deref(), Some("MyDay"));
        assert!(!l.unsure());
        // Without the repo the account (dedicated Altavia) would decide.
        let mut n = w.clone();
        n.project = None;
        assert_eq!(e.label(&n, None, None).project.as_deref(), Some("Altavia"));
    }

    #[test]
    fn an_unknown_repo_is_work_with_the_catch_all_and_one_question_per_repo() {
        let zeta = "/Users/x/work/zeta";
        let e = engine_with_repos(&[zeta], &[]);
        let ws: Vec<Window> = (0..6)
            .map(|i| {
                win(
                    i + 1,
                    CLAUDE,
                    None,
                    &format!("Thread: part {i}"),
                    Some(&format!("{zeta}/pkg{}", i % 2)),
                    None,
                    i * 6,
                    5,
                )
            })
            .collect();
        let ls = e.label_all(&ws, &[], &HashMap::new());
        for l in &ls {
            assert_eq!(l.category, "work");
            assert_eq!(l.project.as_deref(), Some("Personal"));
            assert!(rungs(l).contains(&"project: catch-all"));
            assert_eq!(l.unknown_repo(), Some(zeta));
        }
        let labeled: Vec<crate::model::Labeled> = ws
            .into_iter()
            .zip(ls)
            .map(|(window, label)| crate::model::Labeled { window, label })
            .collect();
        let qs = crate::quick_check::questions(&labeled, &e.engine, &[], 20, 0.0);
        assert_eq!(
            qs.len(),
            1,
            "one question for the repo, not per window or sub-folder"
        );
        assert_eq!(qs[0].repo.as_deref(), Some(zeta));
        assert_eq!(qs[0].window_ids.len(), 6);
    }

    #[test]
    fn a_repo_with_no_project_under_a_folder_rule_takes_the_folders_project_and_is_sure() {
        let repo = "/Users/x/code/Personal/ayadighaith.com";
        let e = engine_with_repos(&[repo], &[]);
        let w = win(
            1,
            CLAUDE,
            None,
            "Thread: homepage",
            Some(repo),
            Some("Personal"),
            0,
            10,
        );
        let l = e.label(&w, None, None);
        assert_eq!(
            (l.category.as_str(), l.project.as_deref()),
            ("work", Some("Personal"))
        );
        assert!(!l.unsure(), "{}", l.confidence);
        assert_eq!(
            l.unknown_repo(),
            None,
            "no question: a folder rule covers it"
        );
    }

    #[test]
    fn claude_code_and_a_served_site_in_a_personal_repo_beat_the_altavia_account_and_words() {
        let repo = "/Users/x/code/Personal/ayadighaith.com";
        let e = engine_with_repos(&[repo], &[]);
        let w = win(
            1,
            CLAUDE,
            None,
            "Thread: homepage",
            Some(repo),
            Some("Altavia"),
            0,
            10,
        );
        let l = e.label(&w, None, None);
        assert_eq!(
            (l.category.as_str(), l.project.as_deref()),
            ("work", Some("Personal"))
        );
        assert!(!l.unsure(), "{}", l.confidence);
        assert_eq!(project_rungs(&l)[0], "project: repo");
        // A server from that folder under the Altavia profile with "Alta" in the title:
        // Personal, not Altavia (a title word never beats the folder rule in a repo).
        let s = win(
            2,
            CHROME,
            Some("localhost:4321"),
            "Portfolio Alta homepage",
            Some(repo),
            Some("Ghaith (altavia.io)"),
            0,
            5,
        );
        let l = e.label(&s, None, None);
        assert_eq!(l.project.as_deref(), Some("Personal"));
        assert!(!l.unsure(), "{}", l.confidence);
    }

    #[test]
    fn claude_code_in_exactly_code_personal_with_no_repo_is_altavia_under_the_altavia_account() {
        // ~/code/Personal is not a git repo: with no repo the dedicated account wins over the broad folder rule.
        let e = engine_with_repos(&[REPOS[0], REPOS[1]], &[]);
        let w = win(
            1,
            CLAUDE,
            None,
            "Thread: plan the week",
            Some("/Users/x/code/Personal"),
            Some("Altavia"),
            0,
            10,
        );
        let l = e.label(&w, None, None);
        assert_eq!(
            (l.category.as_str(), l.project.as_deref()),
            ("work", Some("Altavia"))
        );
        // An account against a folder that is no repo is fairly sure at most.
        assert!(pc(&l) >= 0.6 && pc(&l) < crate::model::Label::SURE, "{}", pc(&l));
        assert!(
            !project_rungs(&l).contains(&"project: repo"),
            "{:?}",
            project_rungs(&l)
        );
        // Control: a real repo inside it still gives Personal under the same account.
        let r = win(
            2,
            CLAUDE,
            None,
            "Thread: plan the week",
            Some(REPOS[1]),
            Some("Altavia"),
            0,
            10,
        );
        assert_eq!(e.label(&r, None, None).project.as_deref(), Some("Personal"));
    }

    #[test]
    fn personal_chats_and_calls_are_play_with_no_project() {
        let e = engine();
        let chat = |id, app: &str, domain: Option<&str>, title: &str| {
            win(id, app, domain, title, None, None, 0, 5)
        };
        let cases = [
            chat(1, CHROME, Some("messenger.com"), "Messenger"),
            chat(2, CHROME, Some("messenger.com"), "Selim - Messenger call"),
            chat(
                3,
                "net.whatsapp.WhatsApp",
                None,
                "Selim - WhatsApp video call",
            ),
            chat(4, "net.whatsapp.WhatsApp", None, "Selim"),
            chat(5, "com.apple.FaceTime", None, "FaceTime"),
        ];
        for w in &cases {
            let l = e.label(w, None, None);
            assert_eq!(l.category, "play", "{:?}", w.title);
            assert_eq!(l.project, None, "{:?}", w.title);
        }
        // Work chat is unchanged.
        let slack = win(
            9,
            "com.tinyspeck.slackmacgap",
            None,
            "Souha",
            None,
            None,
            0,
            5,
        );
        assert_eq!(e.label(&slack, None, None).category, "work");
    }

    #[test]
    fn a_chat_is_work_once_you_say_so_by_a_block_or_a_rule() {
        let chat = win(4, "net.whatsapp.WhatsApp", None, "Selim", None, None, 0, 5);
        // Play by default.
        assert_eq!(engine().label(&chat, None, None).category, "play");
        // You set this one chat to Work: your block wins, and it is sure.
        let o = Override { id: "o".into(), start: chat.start, end: chat.end, category: "work".into(), project: Some("Altavia".into()), kind: "relabel".into(), note: None };
        let l = engine().label(&chat, Some(&o), None);
        assert_eq!((l.category.as_str(), l.project.as_deref(), l.source), ("work", Some("Altavia"), Source::Edit));
        assert_eq!(l.confidence, conf::EDIT);
        // You made the whole app Work with a rule: every chat in it is Work, the web version too.
        let e = with_rules(engine(), |r| {
            r.push(rule("wa-work", Conditions { app: Some("net.whatsapp.WhatsApp".into()), ..Default::default() }, "work", Some("Altavia"), true));
        });
        let l = e.label(&chat, None, None);
        assert_eq!((l.category.as_str(), l.source), ("work", Source::Rule), "{:?}", l.trace);
        assert!(l.confidence >= crate::model::Label::SURE, "{}", l.confidence);
        let web = win(5, CHROME, Some("web.whatsapp.com"), "WhatsApp", None, None, 0, 5);
        assert_eq!(e.label(&web, None, None).category, "work");
        // Another chat app is untouched by that rule.
        let other = win(6, "com.facebook.archon", None, "Selim", None, None, 0, 5);
        assert_eq!(e.label(&other, None, None).category, "play");
    }

    #[test]
    fn web_chats_are_play_like_their_desktop_apps_and_sure() {
        let e = engine();
        let at = |dom: &str, title: &str| win(1, CHROME, Some(dom), title, None, None, 0, 5);
        let sure = crate::model::Label::SURE;
        for (dom, title) in [
            ("messenger.com", "Rasslen Ansi | Messenger"),
            ("web.whatsapp.com", "WhatsApp"),
            ("web.telegram.org", "Telegram Web"),
            ("discord.com", "#general | Discord"),
            ("instagram.com", "Inbox \u{2022} Direct"),
            ("instagram.com", "Instagram \u{2022} Chats"),
            ("facebook.com", "(3) Messenger"),
        ] {
            let l = e.label(&at(dom, title), None, None);
            assert_eq!(l.category, "play", "{dom} {title}");
            assert!(l.trace.iter().any(|t| t.rung == "web chat"), "{dom} {title} {:?}", l.trace);
            assert!(l.confidence >= sure, "{dom} {title} {}", l.confidence);
            assert_eq!(l.project, None, "{dom} {title}");
        }
        let l = e.label(&at("messenger.com", "Rasslen Ansi | Messenger"), None, None);
        assert!(l.trace.iter().any(|t| t.evidence.contains("Messenger in the browser, like the Messenger app")));
        // The rest of those sites is not a chat: it keeps its own label.
        for (dom, title) in [("instagram.com", "Instagram"), ("instagram.com", "Reels"), ("facebook.com", "Facebook")] {
            let l = e.label(&at(dom, title), None, None);
            assert!(!l.trace.iter().any(|t| t.rung == "web chat"), "{dom} {title} {:?}", l.trace);
        }
    }

    #[test]
    fn web_chat_by_url_path_when_the_path_is_known() {
        assert!(web_chat("instagram.com", Some("/direct/inbox/"), "x").is_some());
        assert!(web_chat("www.facebook.com", Some("/messages/t/123"), "x").is_some());
        assert!(web_chat("discord.com", Some("/channels/@me"), "x").is_some());
        assert!(web_chat("instagram.com", Some("/reels/"), "Inbox").is_none());
        assert!(web_chat("facebook.com", Some("/"), "Messenger").is_none());
        assert!(web_chat("example.com", None, "Messenger").is_none());
    }

    #[test]
    fn a_web_chat_follows_your_rule_on_the_desktop_app() {
        let e = with_rules(engine(), |r| {
            r.push(rule(
                "wa-other",
                Conditions {
                    app: Some("net.whatsapp.WhatsApp".into()),
                    ..Default::default()
                },
                "other",
                None,
                true,
            ));
        });
        let web = win(1, CHROME, Some("web.whatsapp.com"), "WhatsApp", None, None, 0, 5);
        let l = e.label(&web, None, None);
        assert_eq!(l.category, "other", "{:?}", l.trace);
        assert!(l.confidence >= crate::model::Label::SURE);
        // A rule on the site itself still wins.
        let e = with_rules(engine(), |r| {
            r.push(rule(
                "site-work",
                Conditions {
                    domain: Some("web.whatsapp.com".into()),
                    ..Default::default()
                },
                "work",
                Some("Altavia"),
                true,
            ));
        });
        assert_eq!(e.label(&web, None, None).category, "work");
    }

    const GLADE_REPO: &str = "/Users/x/code/Personal/glade/platform";

    #[test]
    fn a_repo_under_a_project_named_parent_folder_is_that_project_above_the_folder_rule() {
        let e = engine_with_repos(&[GLADE_REPO], &[]);
        // The real case: the dev server of ~/code/Personal/glade/platform, titled with Glade.
        for title in [
            "Dashboard Glade Software",
            "Dashboard \u{b7} Glade",
            "Dashboard",
        ] {
            let s = win(
                1,
                CHROME,
                Some("localhost:3000"),
                title,
                Some(GLADE_REPO),
                Some("Personal"),
                0,
                5,
            );
            let l = e.label(&s, None, None);
            assert_eq!(l.project.as_deref(), Some("Glade Software"), "{title}");
            assert_eq!(project_rungs(&l)[0], "project: repo", "{title}");
            assert!(!l.unsure(), "{title}: {}", l.confidence);
        }
        // Claude Code in it too, and a sub-folder.
        let c = win(
            2,
            CLAUDE,
            None,
            "Thread: x",
            Some("/Users/x/code/Personal/glade/platform/src"),
            None,
            0,
            5,
        );
        assert_eq!(
            e.label(&c, None, None).project.as_deref(),
            Some("Glade Software")
        );
        // Control: a repo whose parent names nothing stays under the folder rule.
        let o = e.map_repo("/Users/x/code/Personal/Other");
        assert!(o.0.is_none());
        let other = engine_with_repos(&["/Users/x/code/Personal/Other"], &[]);
        let w = win(
            3,
            CLAUDE,
            None,
            "Thread: x",
            Some("/Users/x/code/Personal/Other"),
            None,
            0,
            5,
        );
        assert_eq!(
            other.label(&w, None, None).project.as_deref(),
            Some("Personal")
        );
    }

    #[test]
    fn inside_the_repo_rung_the_order_is_rule_then_name_then_parent_then_title_then_folder_rule() {
        // Explicit repo rule beats the parent folder name.
        let e = with_rules(engine_with_repos(&[GLADE_REPO], &[]), |r| {
            r.push(rule(
                "repo platform",
                Conditions {
                    project: Some(GLADE_REPO.into()),
                    ..Default::default()
                },
                "work",
                Some("Pinecrest"),
                false,
            ));
        });
        assert_eq!(
            e.map_repo(GLADE_REPO).0.map(|o| o.verdict),
            Some("Pinecrest".to_string())
        );
        // The repo's own name beats the parent's.
        let e = engine_with_repos(&["/Users/x/code/Personal/glade/pinecrest"], &[]);
        assert_eq!(
            e.map_repo("/Users/x/code/Personal/glade/pinecrest")
                .0
                .map(|o| o.verdict),
            Some("Pinecrest".to_string())
        );
        // A project word in the title never beats the covering folder rule inside the repo rung.
        let other = "/Users/x/code/Personal/Other";
        let e = engine_with_repos(&[other], &[]);
        let l = e.label(
            &win(
                1,
                CHROME,
                Some("localhost:3000"),
                "Glade Software roadmap",
                Some(other),
                None,
                0,
                5,
            ),
            None,
            None,
        );
        assert_eq!(l.project.as_deref(), Some("Personal"));
        assert!(!l.unsure(), "{}", l.confidence);
    }

    #[test]
    fn a_worktree_served_on_127_with_a_project_word_in_the_title_is_still_the_folders_project() {
        let repo = "/Users/x/code/Personal/ayadighaith.com";
        let e = engine_with_repos(&[repo], &[]);
        let w = win(
            1,
            CHROME,
            Some("127.0.0.1:8091"),
            "Marketing Alta Server",
            Some("/Users/x/code/Personal/ayadighaith.com/.claude/worktrees/marketing"),
            None,
            0,
            2,
        );
        let l = e.label(&w, None, None);
        assert_eq!(
            (l.category.as_str(), l.project.as_deref()),
            ("work", Some("Personal")),
            "{:?}",
            rungs(&l)
        );
        assert!(!l.unsure(), "{}", l.confidence);
    }

    #[test]
    fn a_dedicated_account_beats_screen_words_which_only_lower_confidence() {
        let e = engine_with_repos(&[MYDAY_REPO], &[]);
        let mk =
            |id, min, project| win(id, CLAUDE, None, "Thread: x", Some(project), None, min, 10);
        let slack = |text: Option<&str>| {
            let mut w = win(2, SLACK, None, "Chat", None, Some("Glade Software"), 10, 5);
            w.screen_text = text.map(Into::into);
            w
        };
        let around = |w: Window| vec![mk(1, 0, MYDAY_REPO), w, mk(3, 15, MYDAY_REPO)];
        let with = e.label_all(
            &around(slack(Some("MyDay MyDay sprint notes"))),
            &[],
            &HashMap::new(),
        );
        let without = e.label_all(&around(slack(None)), &[], &HashMap::new());
        assert_eq!(
            with[1].project.as_deref(),
            Some("Glade Software"),
            "{:?}",
            rungs(&with[1])
        );
        assert_eq!(without[1].project.as_deref(), Some("Glade Software"));
        assert!(with[1].confidence <= without[1].confidence);
        // The neighbours do agree with the screen words (the check can fail): the repo windows
        // around are MyDay.
        assert_eq!(with[0].project.as_deref(), Some("MyDay"));
    }

    #[test]
    fn screen_words_against_a_dedicated_account_keep_the_project_and_stay_fairly_sure() {
        let e = engine_with_repos(&[MYDAY_REPO], &[]);
        let mut w = win(1, SLACK, None, "Souha", None, Some("Glade Software"), 0, 27);
        w.screen_text = Some("MyDay MyDay sprint notes".into());
        let l = e.label_all(&[w], &[], &HashMap::new()).remove(0);
        assert_eq!(
            l.project.as_deref(),
            Some("Glade Software"),
            "{:?}",
            rungs(&l)
        );
        assert!(!l.unsure(), "{}", l.confidence);
        assert!(l.confidence >= 0.6, "{}", l.confidence);
    }

    #[test]
    fn title_and_screen_words_both_against_a_dedicated_account_stay_unsure() {
        let e = engine_with_repos(&[MYDAY_REPO], &[]);
        let mut w = win(
            1,
            SLACK,
            None,
            "MyDay sprint notes",
            None,
            Some("Glade Software"),
            0,
            27,
        );
        w.screen_text = Some("MyDay MyDay sprint notes".into());
        let l = e.label_all(&[w], &[], &HashMap::new()).remove(0);
        assert_eq!(
            l.project.as_deref(),
            Some("Glade Software"),
            "{:?}",
            rungs(&l)
        );
        assert!(pc(&l) < crate::model::Label::SURE, "{} {:?}", pc(&l), rungs(&l));
        assert!(pc(&l) <= conf::CONFLICT_ACCOUNT_WINS + 1e-9);
    }

    #[test]
    fn a_supporting_window_uses_its_own_dedicated_account_before_inheriting() {
        let e = engine();
        let personal = |id, min| {
            win(
                id,
                CLAUDE,
                None,
                "Thread: x",
                Some("/Users/x/code/Personal/Other"),
                None,
                min,
                5,
            )
        };
        let tab = win(
            2,
            CHROME,
            None,
            "New Tab",
            None,
            Some("Ghaith (altavia.io)"),
            5,
            2,
        );
        let ls = e.label_all(
            &[personal(1, 0), tab.clone(), personal(3, 8)],
            &[],
            &HashMap::new(),
        );
        assert_eq!(
            (ls[1].category.as_str(), ls[1].project.as_deref()),
            ("work", Some("Altavia")),
            "{:?}",
            rungs(&ls[1])
        );
        // Control: the same tab in a mixed profile still inherits.
        let mut mixed = tab;
        mixed.account = Some("Ghaith (\u{1f7e1} Personal)".into());
        let ls = e.label_all(
            &[personal(1, 0), mixed, personal(3, 8)],
            &[],
            &HashMap::new(),
        );
        assert!(rungs(&ls[1]).contains(&"inherit"));
    }

    #[test]
    fn a_folder_with_no_git_repo_never_gets_the_repo_rung() {
        let scratch = "/Users/x/code/Personal/scratch";
        let e = engine();
        let (repo, folder, unknown) = e.map_repo(scratch);
        assert!(repo.is_none() && folder.is_none() && unknown.is_none());
        // And a folder named like a project, still no repo, gets no repo rung.
        let (repo, folder, unknown) = e.map_repo("/Users/x/code/Personal/glade-notes");
        assert!(repo.is_none() && folder.is_none() && unknown.is_none());
        // Under the Altavia account the account decides, not a folder-rule repo promotion.
        let w = win(
            1,
            CHROME,
            Some("localhost:3000"),
            "page",
            Some(scratch),
            Some("Ghaith (altavia.io)"),
            0,
            5,
        );
        let l = e.label(&w, None, None);
        assert_eq!(l.project.as_deref(), Some("Altavia"), "{:?}", rungs(&l));
        assert!(!project_rungs(&l).contains(&"project: repo"));
        // Control: once it is a repo it does get one.
        let e = engine_with_repos(&[scratch], &[]);
        assert!(e.map_repo(scratch).1.is_some());
    }

    #[test]
    fn life_words_do_not_fire_beside_a_project_word_or_a_work_word() {
        let e = engine();
        // Work, or Unsorted leaning Work: never Play.
        let class = |t: &str| {
            let l = e.label(&win(1, CLAUDE, None, t, None, None, 0, 5), None, None);
            if l.category == cat::UNSORTED { l.lean().unwrap_or_default().to_string() } else { l.category }
        };
        for t in [
            "Thread: MyDay sleep import",
            "Thread: Sleep import not showing",
            "Thread: fix sleep sync",
            "Thread: sleep data showing wrong in the app",
        ] {
            assert_eq!(class(t), "work", "{t}");
        }
        // Control: the life reading still works without them.
        assert_eq!(class("Thread: how to sleep better"), "play");
        assert_eq!(class("Thread: migraine again"), "play");
    }

    #[test]
    fn a_broad_folder_rule_never_beats_a_repo_inside_it() {
        let e = engine_with_repos(&[MYDAY_REPO], &[]);
        let w = win(1, CLAUDE, None, "Thread: x", Some(MYDAY_REPO), None, 0, 5);
        let l = e.label(&w, None, None);
        assert_eq!(l.project.as_deref(), Some("MyDay"));
        let (repo, folder, unknown) = e.map_repo(MYDAY_REPO);
        assert!(repo.is_some() && folder.is_none() && unknown.is_none());
        // A repo no project names falls to the folder rule, as the weaker source.
        let (repo, folder, _) = e.map_repo("/Users/x/code/Personal/Other");
        assert!(repo.is_none());
        assert_eq!(folder.map(|o| o.conf), Some(conf::REPO_FOLDER_RULE));
    }

    #[test]
    fn local_servers_on_127_0_0_1_and_ipv6_loopback_fire_the_repo_rung() {
        let e = engine_with_repos(&[MYDAY_REPO], &[]);
        for domain in [
            "127.0.0.1:5173",
            "[::1]:3000",
            "localhost:3000",
            "0.0.0.0:80",
        ] {
            let w = win(
                1,
                CHROME,
                Some(domain),
                "Home",
                Some(MYDAY_REPO),
                None,
                0,
                5,
            );
            let l = e.label(&w, None, None);
            assert_eq!(l.project.as_deref(), Some("MyDay"), "{domain}");
            assert!(project_rungs(&l).contains(&"project: repo"), "{domain}");
        }
        let bare = win(2, CHROME, Some("::1"), "Home", None, None, 0, 5);
        assert!(is_local(&bare));
    }

    #[test]
    fn repo_lookups_are_cached_per_folder_and_a_worktree_is_its_main_repo() {
        use std::sync::atomic::AtomicUsize;
        use std::sync::Arc;
        let asked = Arc::new(AtomicUsize::new(0));
        let a = asked.clone();
        let finder = RepoFinder::with_probe("/h", move |dir| {
            a.fetch_add(1, Ordering::Relaxed);
            dir == "/h/code/app" || dir == "/h/code/app/.claude/worktrees/x"
        });
        for _ in 0..50 {
            assert_eq!(
                finder.find("/h/code/app/src/deep", &[]).as_deref(),
                Some("/h/code/app")
            );
        }
        // src/deep, src, app: three probes once, then none.
        assert_eq!(asked.load(Ordering::Relaxed), 3);
        assert_eq!(finder.probes(), 3);
        assert_eq!(finder.find("/h/code/none", &[]), None);
        let after_miss = finder.probes();
        assert_eq!(finder.find("/h/code/none", &[]), None);
        assert_eq!(finder.probes(), after_miss);
        // A worktree under .claude/worktrees is its main repo; nothing outside home is probed.
        assert_eq!(
            finder
                .find("/h/code/app/.claude/worktrees/x/src", &[])
                .as_deref(),
            Some("/h/code/app")
        );
        let before = finder.probes();
        assert_eq!(finder.find("/elsewhere/repo", &[]), None);
        assert_eq!(finder.probes(), before);
    }

    #[test]
    fn screen_words_that_repeat_the_account_name_are_not_evidence() {
        let e = engine();
        let mk = |account: &str| {
            ocr(
                win(1, CLAUDE, None, "Thread: x", None, Some(account), 0, 5),
                "Altavia Altavia",
            )
        };
        // Signed in to Altavia: the UI repeats the org name, so it names nothing.
        assert!(e
            .evidence(&mk("Altavia"), Class::AskingAi)
            .screen_words
            .is_none());
        // The same text in a window of another account is evidence (the check can fail).
        assert!(e
            .evidence(&mk("Personal"), Class::AskingAi)
            .screen_words
            .is_some());
        // And it does not raise the confidence of the dedicated account's answer.
        let with = e.label(&mk("Altavia"), None, None);
        let mut bare = mk("Altavia");
        bare.screen_text = None;
        let without = e.label(&bare, None, None);
        assert_eq!(with.confidence, without.confidence);
        assert_eq!(with.project, without.project);
        assert!(!rungs(&with).contains(&"project: screen words"));
        // A title that only repeats the account name is no word either.
        let t = win(2, CLAUDE, None, "Altavia", None, Some("Altavia"), 0, 5);
        assert!(e.evidence(&t, Class::AskingAi).title_words.is_none());
    }

    #[test]
    fn ai_chats_about_shopping_home_and_health_are_life() {
        let e = engine();
        for title in [
            "Thread: Fridge discount at Boulanger",
            "Thread: Which radio should I buy",
            "Thread: dishwasher or not",
            "Thread: migraine again",
        ] {
            let l = e.label(&win(1, CLAUDE, None, title, None, None, 0, 5), None, None);
            assert_eq!(l.category, "play", "{title}");
        }
        // The chatgpt site too.
        let c = win(
            2,
            CHROME,
            Some("chatgpt.com"),
            "Buying a radio",
            None,
            None,
            0,
            5,
        );
        assert_eq!(e.label(&c, None, None).category, "play");
        // A project word in the title keeps it work; so does a tech word beside "purchase".
        let g = win(
            3,
            CLAUDE,
            None,
            "Thread: Glade fridge discount page",
            None,
            None,
            0,
            5,
        );
        assert_eq!(e.class_of(&g).0, Class::AskingAi);
        let s = win(
            4,
            CLAUDE,
            None,
            "Thread: Home server purchase research",
            None,
            None,
            0,
            5,
        );
        assert_eq!(e.class_of(&s).0, Class::AskingAi);
    }

    #[test]
    fn a_supporting_window_inherits_from_foreground_work_only_with_its_project() {
        let e = engine();
        let ws = vec![
            win(1, "com.spotify.client", None, "Song", None, None, 0, 10),
            win(
                2,
                "com.1password.1password",
                None,
                "1Password",
                None,
                None,
                10,
                2,
            ),
            win(
                3,
                "com.apple.dt.Xcode",
                None,
                "App.swift",
                None,
                None,
                12,
                10,
            ),
        ];
        let ls = e.label_all(&ws, &[], &HashMap::new());
        let l = &ls[1];
        assert_eq!(
            (l.category.as_str(), l.project.as_deref()),
            ("work", Some("MyDay"))
        );
        let inh = l.trace.iter().find(|t| t.rung == "inherit").unwrap();
        assert_eq!(inh.evidence, "work next to it");
        // Only the music around it: nothing to inherit from.
        let alone = e.label_all(&ws[..2], &[], &HashMap::new());
        assert_eq!(alone[1].source, Source::Default);
        assert!(alone[1].unsure());
        // Wording follows the verdict.
        assert!(inh.verdict == l.category);
    }

    #[test]
    fn a_linked_claude_project_resolves_to_the_repos_project() {
        let mut e = engine_with_repos(&[MYDAY_REPO], &[]);
        let w = win(
            1,
            CLAUDE,
            None,
            "Thread: pages",
            Some("My wesbite"),
            None,
            0,
            5,
        );
        // An unmapped Claude project says nothing about the category: Unsorted, leaning Work.
        assert!(unsorted_work(&e.label(&w, None, None)));
        e.claude_links
            .insert("my wesbite".into(), MYDAY_REPO.into());
        let l = e.label(&w, None, None);
        assert_eq!(l.project.as_deref(), Some("MyDay"));
        assert!(rungs(&l).contains(&"project: claude project"));
    }

    // ---- round 4 ----------------------------------------------------------------------------

    /// An engine with made-up projects Acme and Birch (and the catch-all Personal).
    fn made_up() -> EngineV3 {
        let mut e = engine();
        e.engine.project_names = vec!["Acme".into(), "Birch".into(), "Personal".into()];
        e.rebuild();
        e
    }

    #[test]
    fn a_professional_network_is_work_with_the_catch_all_unless_a_rule_names_a_project() {
        let e = made_up();
        let w = win(
            1,
            CHROME,
            Some("linkedin.com"),
            "Feed | LinkedIn",
            None,
            Some("Ghaith (Personal)"),
            0,
            5,
        );
        assert_eq!(e.class_of(&w).0, Class::Networking);
        let l = e.label(&w, None, None);
        assert_eq!(
            (l.category.as_str(), l.project.as_deref()),
            ("work", Some("Personal"))
        );
        // With projects to choose from, Quick check asks which (Dec 7); Work itself stays sure.
        assert!(pc(&l) < crate::model::Label::ASK && l.category_confidence() >= crate::model::Label::ASK, "{}", pc(&l));
        // Your own rule names the project.
        let e = with_rules(e, |r| {
            r.insert(
                0,
                rule(
                    "linkedin acme",
                    Conditions {
                        domain: Some("linkedin.com".into()),
                        ..Default::default()
                    },
                    "work",
                    Some("Acme"),
                    true,
                ),
            )
        });
        assert_eq!(e.label(&w, None, None).project.as_deref(), Some("Acme"));
    }

    #[test]
    fn a_bare_app_rule_on_a_window_with_no_title_is_fairly_sure_at_most() {
        let e = with_rules(made_up(), |r| {
            r.insert(
                0,
                rule(
                    "foo app",
                    Conditions {
                        app: Some("com.example.Foo".into()),
                        ..Default::default()
                    },
                    "work",
                    Some("Acme"),
                    true,
                ),
            )
        });
        let bare = win(1, "com.example.Foo", None, "", None, None, 0, 5);
        let l = e.label(&bare, None, None);
        assert_eq!(l.project.as_deref(), Some("Acme"));
        assert!(pc(&l) >= 0.6 && pc(&l) < crate::model::Label::SURE, "{}", pc(&l));
        let titled = win(2, "com.example.Foo", None, "Roadmap", None, None, 0, 5);
        assert!(!e.label(&titled, None, None).unsure());
    }

    #[test]
    fn a_chat_app_with_no_title_is_no_chat_and_not_people() {
        let e = made_up();
        let bare = win(1, "net.whatsapp.WhatsApp", None, "", None, None, 0, 5);
        assert_eq!(e.class_of(&bare).0, Class::Open);
        assert!(e.label(&bare, None, None).unsure());
        assert!(!e.engine.catalog.people(&bare));
        let chat = win(2, "net.whatsapp.WhatsApp", None, "Sam", None, None, 0, 5);
        assert!(e.engine.catalog.people(&chat));
    }

    #[test]
    fn supporting_windows_take_only_agreed_work_never_play() {
        let e = made_up();
        let claude = |id, proj, at| {
            win(
                id,
                CLAUDE,
                None,
                "Thread: x",
                Some(proj),
                Some("Personal"),
                at,
                5,
            )
        };
        let tab = |id, at| {
            win(
                id,
                "com.1password.1password",
                None,
                "Vault",
                None,
                None,
                at,
                1,
            )
        };
        // Both sides the same project: lent, fairly sure.
        let ls = e.label_all(
            &[claude(1, "Acme", 0), tab(2, 5), claude(3, "Acme", 6)],
            &[],
            &HashMap::new(),
        );
        assert_eq!(ls[1].project.as_deref(), Some("Acme"));
        assert!(ls[1].confidence >= 0.6 && ls[1].unsure());
        // Both sides work but different projects: the catch-all.
        let ls = e.label_all(
            &[claude(1, "Acme", 0), tab(2, 5), claude(3, "Birch", 6)],
            &[],
            &HashMap::new(),
        );
        assert_eq!(
            (ls[1].category.as_str(), ls[1].project.as_deref()),
            ("work", Some("Personal"))
        );
        // Play on one side: nothing is lent.
        let video = win(
            4,
            "com.google.Chrome",
            Some("youtube.com"),
            "cats",
            None,
            None,
            0,
            5,
        );
        let ls = e.label_all(
            &[video, tab(2, 5), claude(3, "Acme", 6)],
            &[],
            &HashMap::new(),
        );
        assert!(
            ls[1].unsure() && ls[1].why.starts_with("Can't tell"),
            "{}",
            ls[1].why
        );
    }

    #[test]
    fn deploy_words_make_a_chat_work_with_the_catch_all() {
        let e = made_up();
        let w = win(
            1,
            CLAUDE,
            None,
            "Thread: Deploy latest build to Vercel",
            None,
            Some("Personal"),
            0,
            5,
        );
        let l = e.label(&w, None, None);
        assert_eq!(
            (l.category.as_str(), l.project.as_deref()),
            ("work", Some("Personal"))
        );
        assert!(l.confidence >= 0.6, "{}", l.confidence);
    }

    #[test]
    fn github_is_a_work_site_not_a_deploy_word() {
        let e = made_up();
        // The site is Work whoever you are.
        let site = win(1, CHROME, Some("github.com"), "Notes", None, None, 0, 5);
        assert_eq!(e.label(&site, None, None).category, "work");
        // The word alone in a chat title is not a deploy word.
        let chat = win(2, CLAUDE, None, "Thread: github stars", None, None, 0, 5);
        assert!(
            !rungs(&e.label(&chat, None, None)).contains(&"project: catch-all")
                || e.label(&chat, None, None).category != "work"
                || e.label(&chat, None, None).confidence < 0.6
        );
    }

    #[test]
    fn screen_words_alone_never_name_a_project() {
        let e = made_up();
        let w = ocr(
            win(1, "notion.id", None, "Notes", None, None, 0, 5),
            "Acme budget Acme roadmap",
        );
        let l = e.label(&w, None, None);
        assert_ne!(l.project.as_deref(), Some("Acme"));
    }

    // ---- Quick check never lets a weak hint name a project ----

    fn asked(e: &EngineV3, w: Window, l: Label) -> Vec<crate::quick_check::Question> {
        let ls = vec![crate::model::Labeled { window: w, label: l }];
        crate::quick_check::questions(&ls, &e.engine, &[], 10, 0.0)
    }

    #[test]
    fn quick_check_a_classifier_hint_never_names_a_project_in_the_guess_or_the_options() {
        let text = |t: &str| format!("app=com.google.Chrome dom=github.com acct= fold= h=0 wd=wd | {t}");
        let mut fixes: Vec<Fix> = (0..10)
            .map(|i| Fix { key: format!("a{i}"), text: text("pull request review"), category: "work".into(), project: Some("MyDay".into()), secs: 600.0 })
            .collect();
        fixes.extend((0..10).map(|i| Fix {
            key: format!("b{i}"),
            text: "app=com.apple.dt.Xcode dom= acct= fold=zzz h=5 wd=we | build".into(),
            category: "work".into(),
            project: Some("Glade Software".into()),
            secs: 600.0,
        }));
        let e = engine_with(vec![], &fixes);
        let w = win(1, CHROME, Some("github.com"), "pull request review", None, None, 0, 5);
        let l = e.label(&w, None, None);
        assert!(rungs(&l).contains(&"project: classifier"), "{:?}", rungs(&l));
        // Even a label that carries the hint's project (the old engine did) is not trusted for it.
        let hinted = Label { project: Some("MyDay".into()), ..l.clone() };
        for label in [l, hinted] {
            let qs = asked(&e, w.clone(), label);
            assert_eq!(qs.len(), 1);
            assert_eq!(qs[0].current.project, None, "the guess names no project");
            assert!(qs[0].options.iter().all(|o| o.project.is_none()), "{:?}", qs[0].options);
            assert!(qs[0].options.iter().any(|o| o.category == "work"), "Work itself stays an option");
        }
    }

    #[test]
    fn quick_check_screen_text_naming_a_project_does_not_set_the_project() {
        let e = engine();
        let w = ocr(win(1, "notion.id", None, "Calendar", None, None, 0, 3), "Glade Software launch Glade Software roadmap Glade Software");
        let l = e.label(&w, None, None);
        assert_eq!(l.evidenced_project(), None, "{l:?}");
        let c = e.engine.candidates(&w, &l);
        assert!(c.iter().all(|(_, p)| p.is_none()), "{c:?}");
        // A label whose project came only from screen words or the catch-all is no evidence either.
        for rung in ["project: screen words", "project: catch-all", "project: mixed account hint", "project: local AI"] {
            let weak = Label { category: "work".into(), project: Some("Glade Software".into()), confidence: 0.5, source: Source::Default, why: String::new(), model: None, trace: vec![TraceStep { rung: rung.into(), verdict: "Glade Software".into(), evidence: String::new() }], split: None };
            assert_eq!(weak.evidenced_project(), None, "{rung}");
            let c = e.engine.candidates(&w, &weak);
            assert!(c.iter().all(|(_, p)| p.is_none()), "{rung}: {c:?}");
        }
    }

    #[test]
    fn quick_check_real_evidence_still_names_the_project() {
        let e = engine_with_repos(&[MYDAY_REPO], &[]);
        // A repo.
        let w = win(1, CLAUDE, None, "Thread: fix the matcher", Some(&format!("{MYDAY_REPO}/src-tauri")), None, 0, 10);
        let l = e.label(&w, None, None);
        assert_eq!(l.evidenced_project(), Some("MyDay"));
        assert_eq!(e.engine.candidates(&w, &l)[0], ("work".to_string(), Some("MyDay".to_string())));
        // An account.
        let w = win(2, SLACK, None, "#general - Tallgrass - Slack", None, Some("Tallgrass"), 20, 10);
        let l = e.label(&w, None, None);
        assert_eq!(l.evidenced_project(), Some("Tallgrass"), "{l:?}");
        assert_eq!(e.engine.candidates(&w, &l)[0], ("work".to_string(), Some("Tallgrass".to_string())));
        // A guess that is unsure but rests on a repo still names it in the question.
        let unsure = Label { split: Some(Sureness { category: 0.9, project: Some(0.5), lean: None }), ..l };
        let qs = asked(&e, w, unsure);
        assert_eq!(qs[0].current.project.as_deref(), Some("Tallgrass"));
        // Your own fix.
        let w = win(3, CHROME, Some("github.com"), "pull request review", None, None, 40, 5);
        let o = Override { id: "o".into(), start: w.start, end: w.end, category: "work".into(), project: Some("Pinecrest".into()), kind: "relabel".into(), note: None };
        let l = e.label(&w, Some(&o), None);
        assert_eq!(l.evidenced_project(), Some("Pinecrest"));
    }

    /// A card of one Claude window with no title of its own: the title names the project only when
    /// the label does, and the label only when real evidence (here, the Claude project) names it.
    fn claude_card(e: &EngineV3, claude_project: Option<&str>) -> (Label, crate::merge::Card) {
        let w = win(1, CLAUDE, None, "Claude", claude_project, None, 0, 85);
        let label = e.label(&w, None, None);
        let ls = vec![crate::model::Labeled { window: w, label: label.clone() }];
        let cards = crate::merge::merge(&ls, &[], &crate::merge::Policy::default());
        (label, cards.into_iter().next().unwrap())
    }

    #[test]
    fn the_card_title_and_the_card_label_never_disagree_on_the_project_evidence_backed() {
        let e = made_up();
        // A Claude project that is a project's own name is real evidence: label, card and title all say Acme.
        let (l, c) = claude_card(&e, Some("Acme"));
        assert_eq!(l.evidenced_project(), Some("Acme"), "{l:?}");
        assert_eq!(c.project.as_deref(), Some("Acme"));
        assert_eq!(c.name, "Working with Claude on Acme");
    }

    #[test]
    fn the_card_title_and_the_card_label_never_disagree_on_the_project_weak_hint() {
        let e = made_up();
        // Nothing names a project or says Work: the label is Unsorted, and neither the card's
        // project nor its title claims one.
        for claude_project in [None, Some("Unmapped thread project")] {
            let (l, c) = claude_card(&e, claude_project);
            // Nothing says Work: Unsorted, so no project and no catch-all either.
            assert!(unsorted_work(&l), "{l:?}");
            assert_eq!(l.evidenced_project(), None);
            assert_eq!(c.project, None);
            assert!(c.top.iter().all(|t| t.project.is_none()));
            assert_eq!(c.name, "Working with Claude", "{claude_project:?}");
            assert!(!c.name.contains("Personal"));
        }
    }

    #[test]
    fn a_class_default_moves_every_app_of_that_class() {
        let mut e = engine();
        let w = win(
            1,
            "com.spotify.client",
            None,
            "Focus mix",
            None,
            None,
            0,
            20,
        );
        let before = e.label(&w, None, None);
        assert_eq!(before.category, "play", "{before:?}");
        e.class_defaults.insert(Class::Listening, cat::WORK.into());
        let after = e.label(&w, None, None);
        assert_eq!(after.category, cat::WORK, "{after:?}");
        assert!(
            after.why.contains(Class::Listening.group_name()),
            "{after:?}"
        );
        // Another class keeps its built-in default.
        let yt = e.label(
            &win(2, CHROME, Some("youtube.com"), "Lofi", None, None, 30, 5),
            None,
            None,
        );
        assert_ne!(yt.why, after.why);
        // A rule naming the app itself beats your default for its whole kind.
        let mut ruled = engine_with(
            vec![rule("r", Conditions { app: Some("com.spotify.client".into()), ..Default::default() }, "other", None, true)],
            &[],
        );
        ruled.class_defaults.insert(Class::Listening, cat::WORK.into());
        let r = ruled.label(&w, None, None);
        assert_eq!(r.category, cat::OTHER, "{r:?}");
        // An edit still wins over the default.
        let o = Override {
            id: "o".into(),
            start: 0,
            end: 1,
            category: "play".into(),
            project: None,
            kind: "relabel".into(),
            note: None,
        };
        assert_eq!(e.label(&w, Some(&o), None).category, "play");
    }

    #[test]
    fn every_changeable_class_has_a_group_name() {
        for c in Class::CHANGEABLE {
            assert!(!c.group_name().is_empty(), "{c:?}");
        }
    }
}
