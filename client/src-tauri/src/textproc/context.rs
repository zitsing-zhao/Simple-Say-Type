//! Coarse writing-context detection from active foreground app metadata.
//! Ported from `client/src/services/polish/context.ts`.

use crate::context::AppContext;
use crate::textproc::js::{js_to_lowercase, js_trim, JS_WS_CHARS};
use crate::textproc::WritingContext;
use once_cell::sync::OnceCell;
use regex::Regex;
use std::collections::{HashMap, HashSet};

struct ContextTables {
    browsers: HashSet<&'static str>,
    process_context: HashMap<&'static str, WritingContext>,
    bundle_context: HashMap<&'static str, WritingContext>,
    console_classes: HashSet<&'static str>,
    browser_sites: HashMap<&'static str, WritingContext>,
    non_prose_re: Regex,
    browser_title_suffix: Regex,
    browser_profile_suffix: Regex,
    leading_unread_badge: Regex,
    title_segment_split: Regex,
}

static TABLES: OnceCell<ContextTables> = OnceCell::new();

fn tables() -> &'static ContextTables {
    TABLES.get_or_init(|| {
        let browsers: HashSet<&'static str> = [
            "chrome",
            "msedge",
            "firefox",
            "brave",
            "vivaldi",
            "opera",
            "opera_gx",
            "arc",
            "zen",
            "waterfox",
            "librewolf",
            "floorp",
            "thorium",
            "chromium",
            "centbrowser",
            "360chrome",
            "360se",
            "qqbrowser",
            "sogouexplorer",
            "quark",
            "safari",
        ]
        .into_iter()
        .collect();

        let process_context: HashMap<&'static str, WritingContext> = [
            // Terminals and shells -> coding
            ("windowsterminal", WritingContext::Coding),
            ("wt", WritingContext::Coding),
            ("cmd", WritingContext::Coding),
            ("powershell", WritingContext::Coding),
            ("pwsh", WritingContext::Coding),
            ("conhost", WritingContext::Coding),
            ("mintty", WritingContext::Coding),
            ("wezterm-gui", WritingContext::Coding),
            ("wezterm", WritingContext::Coding),
            ("alacritty", WritingContext::Coding),
            ("kitty", WritingContext::Coding),
            ("hyper", WritingContext::Coding),
            ("tabby", WritingContext::Coding),
            ("warp", WritingContext::Coding),
            ("conemu", WritingContext::Coding),
            ("conemu64", WritingContext::Coding),
            ("cmder", WritingContext::Coding),
            ("mobaxterm", WritingContext::Coding),
            ("putty", WritingContext::Coding),
            ("termius", WritingContext::Coding),
            ("xshell", WritingContext::Coding),
            ("securecrt", WritingContext::Coding),
            ("git-bash", WritingContext::Coding),
            ("bash", WritingContext::Coding),
            ("wsl", WritingContext::Coding),
            ("rio", WritingContext::Coding),
            ("ghostty", WritingContext::Coding),
            ("foot", WritingContext::Coding),
            ("iterm2", WritingContext::Coding),
            ("terminal", WritingContext::Coding),
            // Code editors and IDEs -> coding
            ("code", WritingContext::Coding),
            ("code - insiders", WritingContext::Coding),
            ("codium", WritingContext::Coding),
            ("vscodium", WritingContext::Coding),
            ("devenv", WritingContext::Coding),
            ("sublime_text", WritingContext::Coding),
            ("notepad++", WritingContext::Coding),
            ("zed", WritingContext::Coding),
            ("neovide", WritingContext::Coding),
            ("gvim", WritingContext::Coding),
            ("vim", WritingContext::Coding),
            ("nvim", WritingContext::Coding),
            ("emacs", WritingContext::Coding),
            ("hx", WritingContext::Coding),
            ("fleet", WritingContext::Coding),
            ("windsurf", WritingContext::Coding),
            ("trae", WritingContext::Coding),
            ("trae cn", WritingContext::Coding),
            ("kiro", WritingContext::Coding),
            ("antigravity", WritingContext::Coding),
            ("qoder", WritingContext::Coding),
            ("void", WritingContext::Coding),
            ("pearai", WritingContext::Coding),
            ("positron", WritingContext::Coding),
            ("xcode", WritingContext::Coding),
            ("androidstudio64", WritingContext::Coding),
            ("studio64", WritingContext::Coding),
            ("idea64", WritingContext::Coding),
            ("idea", WritingContext::Coding),
            ("pycharm64", WritingContext::Coding),
            ("pycharm", WritingContext::Coding),
            ("webstorm64", WritingContext::Coding),
            ("webstorm", WritingContext::Coding),
            ("goland64", WritingContext::Coding),
            ("goland", WritingContext::Coding),
            ("clion64", WritingContext::Coding),
            ("clion", WritingContext::Coding),
            ("rider64", WritingContext::Coding),
            ("rider", WritingContext::Coding),
            ("rustrover64", WritingContext::Coding),
            ("rustrover", WritingContext::Coding),
            ("phpstorm64", WritingContext::Coding),
            ("phpstorm", WritingContext::Coding),
            ("rubymine64", WritingContext::Coding),
            ("rubymine", WritingContext::Coding),
            ("datagrip64", WritingContext::Coding),
            ("datagrip", WritingContext::Coding),
            ("eclipse", WritingContext::Coding),
            ("netbeans64", WritingContext::Coding),
            ("qtcreator", WritingContext::Coding),
            ("hbuilderx", WritingContext::Coding),
            // AI coding tools -> coding
            ("lody", WritingContext::Coding),
            ("lody-desktop", WritingContext::Coding),
            ("claude", WritingContext::Coding),
            ("codex", WritingContext::Coding),
            ("cursor", WritingContext::Coding),
            ("opencode", WritingContext::Coding),
            ("aider", WritingContext::Coding),
            ("cline", WritingContext::Coding),
            ("paseo", WritingContext::Coding),
            ("herdr", WritingContext::Coding),
            // Chat and messaging apps -> chat
            ("weixin", WritingContext::Chat),
            ("wechat", WritingContext::Chat),
            ("qq", WritingContext::Chat),
            ("tim", WritingContext::Chat),
            ("wxwork", WritingContext::Chat),
            ("dingtalk", WritingContext::Chat),
            ("teams", WritingContext::Chat),
            ("ms-teams", WritingContext::Chat),
            ("slack", WritingContext::Chat),
            ("discord", WritingContext::Chat),
            ("telegram", WritingContext::Chat),
            ("whatsapp", WritingContext::Chat),
            ("whatsapp.root", WritingContext::Chat),
            ("signal", WritingContext::Chat),
            ("line", WritingContext::Chat),
            ("kakaotalk", WritingContext::Chat),
            ("viber", WritingContext::Chat),
            ("skype", WritingContext::Chat),
            ("messenger", WritingContext::Chat),
            ("element", WritingContext::Chat),
            ("zulip", WritingContext::Chat),
            ("mattermost", WritingContext::Chat),
            ("rocket.chat", WritingContext::Chat),
            ("popo", WritingContext::Chat),
            // Email clients -> email
            ("outlook", WritingContext::Email),
            ("olk", WritingContext::Email),
            ("hxmail", WritingContext::Email),
            ("thunderbird", WritingContext::Email),
            ("betterbird", WritingContext::Email),
            ("mailspring", WritingContext::Email),
            ("foxmail", WritingContext::Email),
            ("spark", WritingContext::Email),
            ("sparkdesktop", WritingContext::Email),
            ("emclient", WritingContext::Email),
            ("mailclient", WritingContext::Email),
            ("postbox", WritingContext::Email),
            ("proton mail", WritingContext::Email),
            ("protonmail", WritingContext::Email),
            ("superhuman", WritingContext::Email),
            ("canarymail", WritingContext::Email),
            ("neteasemail", WritingContext::Email),
            ("mailmaster", WritingContext::Email),
            ("tutanota desktop", WritingContext::Email),
            ("tuta desktop", WritingContext::Email),
            ("airmail", WritingContext::Email),
            // Note-taking and writing apps -> notes
            ("obsidian", WritingContext::Notes),
            ("notion", WritingContext::Notes),
            ("onenote", WritingContext::Notes),
            ("onenoteim", WritingContext::Notes),
            ("evernote", WritingContext::Notes),
            ("logseq", WritingContext::Notes),
            ("typora", WritingContext::Notes),
            ("joplin", WritingContext::Notes),
            ("anytype", WritingContext::Notes),
            ("siyuan", WritingContext::Notes),
            ("craft", WritingContext::Notes),
            ("roam research", WritingContext::Notes),
            ("simplenote", WritingContext::Notes),
            ("standard notes", WritingContext::Notes),
            ("workflowy", WritingContext::Notes),
            ("dynalist", WritingContext::Notes),
            ("heptabase", WritingContext::Notes),
            ("capacities", WritingContext::Notes),
            ("affine", WritingContext::Notes),
            ("appflowy", WritingContext::Notes),
            ("remnote", WritingContext::Notes),
            ("bear", WritingContext::Notes),
            ("ulysses", WritingContext::Notes),
            ("iawriter", WritingContext::Notes),
            ("marktext", WritingContext::Notes),
            ("zettlr", WritingContext::Notes),
            ("microsoft.notes", WritingContext::Notes),
            ("winword", WritingContext::Notes),
            ("wps", WritingContext::Notes),
        ]
        .into_iter()
        .collect();

        let bundle_context: HashMap<&'static str, WritingContext> = [
            ("com.microsoft.vscode", WritingContext::Coding),
            ("com.todesktop.230313mzl4w4u92", WritingContext::Coding),
            ("com.anthropic.claudefordesktop", WritingContext::Coding),
            ("dev.kiro.desktop", WritingContext::Coding),
            ("com.apple.terminal", WritingContext::Coding),
            ("com.googlecode.iterm2", WritingContext::Coding),
            ("com.tencent.xinwechat", WritingContext::Chat),
            ("com.tencent.qq", WritingContext::Chat),
            ("com.tencent.weworkmac", WritingContext::Chat),
            ("com.alibaba.dingtalkmac", WritingContext::Chat),
            ("com.microsoft.teams2", WritingContext::Chat),
            ("com.microsoft.teams", WritingContext::Chat),
            ("com.tinyspeck.slackmacgap", WritingContext::Chat),
            ("com.hnc.discord", WritingContext::Chat),
            ("ru.keepcoder.telegram", WritingContext::Chat),
            ("net.whatsapp.whatsapp", WritingContext::Chat),
            ("com.microsoft.outlook", WritingContext::Email),
            ("com.apple.mail", WritingContext::Email),
            ("md.obsidian", WritingContext::Notes),
            ("notion.id", WritingContext::Notes),
            ("com.microsoft.word", WritingContext::Notes),
            ("com.apple.notes", WritingContext::Notes),
        ]
        .into_iter()
        .collect();

        let console_classes: HashSet<&'static str> = [
            "consolewindowclass",
            "cascadia_hosting_window_class",
            "mintty",
            "virtualconsoleclass",
        ]
        .into_iter()
        .collect();

        let browser_sites: HashMap<&'static str, WritingContext> = [
            // Email
            ("gmail", WritingContext::Email),
            ("google mail", WritingContext::Email),
            ("outlook", WritingContext::Email),
            ("outlook web", WritingContext::Email),
            ("outlook mail", WritingContext::Email),
            ("proton mail", WritingContext::Email),
            ("protonmail", WritingContext::Email),
            ("fastmail", WritingContext::Email),
            ("yahoo mail", WritingContext::Email),
            ("icloud mail", WritingContext::Email),
            ("zoho mail", WritingContext::Email),
            ("hey", WritingContext::Email),
            ("superhuman", WritingContext::Email),
            ("tuta mail", WritingContext::Email),
            ("qq mail", WritingContext::Email),
            ("qq邮箱", WritingContext::Email),
            ("网易邮箱", WritingContext::Email),
            ("163网易免费邮", WritingContext::Email),
            ("126网易免费邮", WritingContext::Email),
            // Chat
            ("slack", WritingContext::Chat),
            ("discord", WritingContext::Chat),
            ("microsoft teams", WritingContext::Chat),
            ("teams", WritingContext::Chat),
            ("whatsapp", WritingContext::Chat),
            ("telegram", WritingContext::Chat),
            ("telegram web", WritingContext::Chat),
            ("messenger", WritingContext::Chat),
            ("wechat", WritingContext::Chat),
            ("微信网页版", WritingContext::Chat),
            ("google chat", WritingContext::Chat),
            ("zulip", WritingContext::Chat),
            ("mattermost", WritingContext::Chat),
            ("element", WritingContext::Chat),
            // Coding & AI coding tools
            ("github", WritingContext::Coding),
            ("github codespaces", WritingContext::Coding),
            ("gitlab", WritingContext::Coding),
            ("bitbucket", WritingContext::Coding),
            ("gitee", WritingContext::Coding),
            ("codeberg", WritingContext::Coding),
            ("claude", WritingContext::Coding),
            ("claude code", WritingContext::Coding),
            ("codex", WritingContext::Coding),
            ("lody", WritingContext::Coding),
            ("cursor", WritingContext::Coding),
            ("replit", WritingContext::Coding),
            ("codesandbox", WritingContext::Coding),
            ("stackblitz", WritingContext::Coding),
            ("jupyter", WritingContext::Coding),
            ("jupyterlab", WritingContext::Coding),
            ("google colab", WritingContext::Coding),
            ("visual studio code", WritingContext::Coding),
            ("vscode.dev", WritingContext::Coding),
            ("github.dev", WritingContext::Coding),
            ("stack overflow", WritingContext::Coding),
            // Notes & documents
            ("notion", WritingContext::Notes),
            ("google docs", WritingContext::Notes),
            ("microsoft word", WritingContext::Notes),
            ("onenote", WritingContext::Notes),
            ("evernote", WritingContext::Notes),
            ("confluence", WritingContext::Notes),
            ("coda", WritingContext::Notes),
            ("obsidian", WritingContext::Notes),
            ("craft", WritingContext::Notes),
            ("google keep", WritingContext::Notes),
            ("icloud notes", WritingContext::Notes),
            ("hackmd", WritingContext::Notes),
            ("dropbox paper", WritingContext::Notes),
            ("语雀", WritingContext::Notes),
            ("flomo", WritingContext::Notes),
            ("wolai", WritingContext::Notes),
        ]
        .into_iter()
        .collect();

        let ws = format!(r"(?u:[{JS_WS_CHARS}])");
        let ws_dash = format!(r"(?u:[{JS_WS_CHARS}_-])");
        let dash_sep = r"(?u:[-–—|])";
        let dash_only = r"(?u:[-–—])";
        // JS `.` without `/s` excludes `\n`, `\r`, `\u{2028}`, `\u{2029}`.
        let js_dot = r"(?u:[^\n\r\u{2028}\u{2029}])";

        let non_prose_re = Regex::new(&format!(
            r"(?-u:\b)(?i-u:omnibox|urlbar|address{ws_dash}*bar|location{ws_dash}*bar|search{ws_dash}*box|search{ws_dash}*bar|search{ws_dash}*input|find{ws_dash}*input|find{ws_dash}*bar|filter{ws_dash}*input)|(?i-u:address and search bar)|地址和搜索栏|地址栏|搜索框"
        ))
        .unwrap();

        let browser_title_suffix = Regex::new(&format!(
            r"(?i-u:{ws}*{dash_sep}{ws}*(?:google chrome|microsoft{ws}*edge|mozilla firefox|brave|vivaldi|opera(?:{ws}+gx)?|arc|zen browser|waterfox|librewolf|floorp|thorium|chromium|safari)(?:{ws}*{dash_only}{ws}*(?:inprivate|incognito|guest|profile{ws}+[0-9]+|personal|work|{js_dot}+))?$)"
        ))
        .unwrap();

        let browser_profile_suffix = Regex::new(&format!(
            r"(?i-u:{ws}*{dash_only}{ws}*(?:profile{ws}+[0-9]+|personal|work|inprivate|incognito|guest){ws}*$)"
        ))
        .unwrap();

        let leading_unread_badge = Regex::new(&format!(
            r"^(?:\([0-9]+\+?\)|\[[0-9]+\+?\]|[•*●]){ws}*"
        ))
        .unwrap();

        let title_segment_split = Regex::new(&format!(r"{ws}+(?:[-–—|·]){ws}+")).unwrap();

        ContextTables {
            browsers,
            process_context,
            bundle_context,
            console_classes,
            browser_sites,
            non_prose_re,
            browser_title_suffix,
            browser_profile_suffix,
            leading_unread_badge,
            title_segment_split,
        }
    })
}

fn normalize_process_stem(process_name: &str) -> String {
    let trimmed = js_trim(process_name);
    if trimmed.is_empty() {
        return String::new();
    }
    let sep = trimmed.rfind(['\\', '/']);
    let base_slice = match sep {
        Some(idx) => &trimmed[idx + 1..],
        None => trimmed,
    };
    let base = js_to_lowercase(base_slice);
    if let Some(stripped) = base.strip_suffix(".exe") {
        stripped.to_string()
    } else {
        base
    }
}

fn is_non_prose_field(app: &AppContext, t: &ContextTables) -> bool {
    let control_type = js_to_lowercase(js_trim(&app.control_type));
    if control_type == "search" || control_type == "searchbox" {
        return true;
    }
    for raw in [&app.automation_id, &app.focus_class] {
        if js_trim(raw).is_empty() {
            continue;
        }
        if t.non_prose_re.is_match(raw) {
            return true;
        }
    }
    false
}

fn strip_browser_chrome(title: &str, t: &ContextTables) -> String {
    let trimmed = js_trim(title);
    let step1 = t.browser_title_suffix.replace(trimmed, "");
    let step1_trimmed = js_trim(&step1);
    let step2 = t.browser_profile_suffix.replace(step1_trimmed, "");
    js_trim(&step2).to_string()
}

fn normalize_site_token(segment: &str, t: &ContextTables) -> String {
    let stripped = t.leading_unread_badge.replace(segment, "");
    js_to_lowercase(js_trim(&stripped))
}

fn detect_browser_site_context(window_title: &str, t: &ContextTables) -> WritingContext {
    if js_trim(window_title).is_empty() {
        return WritingContext::Neutral;
    }
    let page_title = strip_browser_chrome(window_title, t);
    if page_title.is_empty() {
        return WritingContext::Neutral;
    }

    let exact_key = normalize_site_token(&page_title, t);
    if let Some(&ctx) = t.browser_sites.get(exact_key.as_str()) {
        return ctx;
    }

    let segments: Vec<String> = t
        .title_segment_split
        .split(&page_title)
        .map(|seg| normalize_site_token(seg, t))
        .filter(|s| !s.is_empty())
        .collect();
    if segments.is_empty() {
        return WritingContext::Neutral;
    }

    let endpoints: Vec<&str> = if segments.len() == 1 {
        vec![segments[0].as_str()]
    } else {
        vec![
            segments[0].as_str(),
            segments[segments.len() - 1].as_str(),
        ]
    };

    let mut matched: Option<WritingContext> = None;
    for token in endpoints {
        if let Some(&found) = t.browser_sites.get(token) {
            match matched {
                None => matched = Some(found),
                Some(prev) if prev == found => {}
                Some(_) => return WritingContext::Neutral,
            }
        }
    }

    matched.unwrap_or(WritingContext::Neutral)
}

/// Port of `detectWritingContext`.
pub(crate) fn detect_writing_context(app: &AppContext) -> WritingContext {
    if app.is_password {
        return WritingContext::Neutral;
    }
    let t = tables();
    if is_non_prose_field(app, t) {
        return WritingContext::Neutral;
    }

    let stem = normalize_process_stem(&app.process_name);
    if !stem.is_empty() {
        if t.browsers.contains(stem.as_str()) {
            return detect_browser_site_context(&app.window_title, t);
        }
        if let Some(&ctx) = t.process_context.get(stem.as_str()) {
            return ctx;
        }
    }

    let bundle_id = js_to_lowercase(js_trim(&app.bundle_id));
    if !bundle_id.is_empty() {
        if let Some(&ctx) = t.bundle_context.get(bundle_id.as_str()) {
            return ctx;
        }
    }

    let window_class = js_to_lowercase(js_trim(&app.window_class));
    if !window_class.is_empty() && t.console_classes.contains(window_class.as_str()) {
        return WritingContext::Coding;
    }

    WritingContext::Neutral
}
