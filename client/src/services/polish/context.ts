import type { ActiveAppContext } from '@/types/appContext'
import type { WritingContext } from './contract'

type NonNeutralContext = Exclude<WritingContext, 'neutral'>

const BROWSER_PROCESSES = new Set([
  'chrome',
  'msedge',
  'firefox',
  'brave',
  'vivaldi',
  'opera',
  'opera_gx',
  'arc',
  'zen',
  'waterfox',
  'librewolf',
  'floorp',
  'thorium',
  'chromium',
  'centbrowser',
  '360chrome',
  '360se',
  'qqbrowser',
  'sogouexplorer',
  'quark',
  'safari',
])

const PROCESS_CONTEXT: ReadonlyMap<string, NonNeutralContext> = new Map<string, NonNeutralContext>([
  // Terminals and shells -> coding
  ['windowsterminal', 'coding'],
  ['wt', 'coding'],
  ['cmd', 'coding'],
  ['powershell', 'coding'],
  ['pwsh', 'coding'],
  ['conhost', 'coding'],
  ['mintty', 'coding'],
  ['wezterm-gui', 'coding'],
  ['wezterm', 'coding'],
  ['alacritty', 'coding'],
  ['kitty', 'coding'],
  ['hyper', 'coding'],
  ['tabby', 'coding'],
  ['warp', 'coding'],
  ['conemu', 'coding'],
  ['conemu64', 'coding'],
  ['cmder', 'coding'],
  ['mobaxterm', 'coding'],
  ['putty', 'coding'],
  ['termius', 'coding'],
  ['xshell', 'coding'],
  ['securecrt', 'coding'],
  ['git-bash', 'coding'],
  ['bash', 'coding'],
  ['wsl', 'coding'],
  ['rio', 'coding'],
  ['ghostty', 'coding'],
  ['foot', 'coding'],
  ['iterm2', 'coding'],
  ['terminal', 'coding'],

  // Code editors and IDEs -> coding
  ['code', 'coding'],
  ['code - insiders', 'coding'],
  ['codium', 'coding'],
  ['vscodium', 'coding'],
  ['devenv', 'coding'],
  ['sublime_text', 'coding'],
  ['notepad++', 'coding'],
  ['zed', 'coding'],
  ['neovide', 'coding'],
  ['gvim', 'coding'],
  ['vim', 'coding'],
  ['nvim', 'coding'],
  ['emacs', 'coding'],
  ['hx', 'coding'],
  ['fleet', 'coding'],
  ['windsurf', 'coding'],
  ['trae', 'coding'],
  ['trae cn', 'coding'],
  ['kiro', 'coding'],
  ['antigravity', 'coding'],
  ['qoder', 'coding'],
  ['void', 'coding'],
  ['pearai', 'coding'],
  ['positron', 'coding'],
  ['xcode', 'coding'],
  ['androidstudio64', 'coding'],
  ['studio64', 'coding'],
  ['idea64', 'coding'],
  ['idea', 'coding'],
  ['pycharm64', 'coding'],
  ['pycharm', 'coding'],
  ['webstorm64', 'coding'],
  ['webstorm', 'coding'],
  ['goland64', 'coding'],
  ['goland', 'coding'],
  ['clion64', 'coding'],
  ['clion', 'coding'],
  ['rider64', 'coding'],
  ['rider', 'coding'],
  ['rustrover64', 'coding'],
  ['rustrover', 'coding'],
  ['phpstorm64', 'coding'],
  ['phpstorm', 'coding'],
  ['rubymine64', 'coding'],
  ['rubymine', 'coding'],
  ['datagrip64', 'coding'],
  ['datagrip', 'coding'],
  ['eclipse', 'coding'],
  ['netbeans64', 'coding'],
  ['qtcreator', 'coding'],
  ['hbuilderx', 'coding'],

  // AI coding tools -> coding
  ['lody', 'coding'],
  ['lody-desktop', 'coding'],
  ['claude', 'coding'],
  ['codex', 'coding'],
  ['cursor', 'coding'],
  ['opencode', 'coding'],
  ['aider', 'coding'],
  ['cline', 'coding'],
  ['paseo', 'coding'],
  ['herdr', 'coding'],

  // Chat and messaging apps -> chat
  ['weixin', 'chat'],
  ['wechat', 'chat'],
  ['qq', 'chat'],
  ['tim', 'chat'],
  ['wxwork', 'chat'],
  ['dingtalk', 'chat'],
  ['teams', 'chat'],
  ['ms-teams', 'chat'],
  ['slack', 'chat'],
  ['discord', 'chat'],
  ['telegram', 'chat'],
  ['whatsapp', 'chat'],
  ['whatsapp.root', 'chat'],
  ['signal', 'chat'],
  ['line', 'chat'],
  ['kakaotalk', 'chat'],
  ['viber', 'chat'],
  ['skype', 'chat'],
  ['messenger', 'chat'],
  ['element', 'chat'],
  ['zulip', 'chat'],
  ['mattermost', 'chat'],
  ['rocket.chat', 'chat'],
  ['popo', 'chat'],

  // Email clients -> email
  ['outlook', 'email'],
  ['olk', 'email'],
  ['hxmail', 'email'],
  ['thunderbird', 'email'],
  ['betterbird', 'email'],
  ['mailspring', 'email'],
  ['foxmail', 'email'],
  ['spark', 'email'],
  ['sparkdesktop', 'email'],
  ['emclient', 'email'],
  ['mailclient', 'email'],
  ['postbox', 'email'],
  ['proton mail', 'email'],
  ['protonmail', 'email'],
  ['superhuman', 'email'],
  ['canarymail', 'email'],
  ['neteasemail', 'email'],
  ['mailmaster', 'email'],
  ['tutanota desktop', 'email'],
  ['tuta desktop', 'email'],
  ['airmail', 'email'],

  // Note-taking and writing apps -> notes (generic Notepad stays neutral)
  ['obsidian', 'notes'],
  ['notion', 'notes'],
  ['onenote', 'notes'],
  ['onenoteim', 'notes'],
  ['evernote', 'notes'],
  ['logseq', 'notes'],
  ['typora', 'notes'],
  ['joplin', 'notes'],
  ['anytype', 'notes'],
  ['siyuan', 'notes'],
  ['craft', 'notes'],
  ['roam research', 'notes'],
  ['simplenote', 'notes'],
  ['standard notes', 'notes'],
  ['workflowy', 'notes'],
  ['dynalist', 'notes'],
  ['heptabase', 'notes'],
  ['capacities', 'notes'],
  ['affine', 'notes'],
  ['appflowy', 'notes'],
  ['remnote', 'notes'],
  ['bear', 'notes'],
  ['ulysses', 'notes'],
  ['iawriter', 'notes'],
  ['marktext', 'notes'],
  ['zettlr', 'notes'],
  ['microsoft.notes', 'notes'],
  ['winword', 'notes'],
  ['wps', 'notes'],
])

const BUNDLE_ID_CONTEXT: ReadonlyMap<string, NonNeutralContext> = new Map<string, NonNeutralContext>([
  ['com.microsoft.vscode', 'coding'],
  ['com.todesktop.230313mzl4w4u92', 'coding'],
  ['com.anthropic.claudefordesktop', 'coding'],
  ['dev.kiro.desktop', 'coding'],
  ['com.apple.terminal', 'coding'],
  ['com.googlecode.iterm2', 'coding'],
  ['com.tencent.xinwechat', 'chat'],
  ['com.tencent.qq', 'chat'],
  ['com.tencent.weworkmac', 'chat'],
  ['com.alibaba.dingtalkmac', 'chat'],
  ['com.microsoft.teams2', 'chat'],
  ['com.microsoft.teams', 'chat'],
  ['com.tinyspeck.slackmacgap', 'chat'],
  ['com.hnc.discord', 'chat'],
  ['ru.keepcoder.telegram', 'chat'],
  ['net.whatsapp.whatsapp', 'chat'],
  ['com.microsoft.outlook', 'email'],
  ['com.apple.mail', 'email'],
  ['md.obsidian', 'notes'],
  ['notion.id', 'notes'],
  ['com.microsoft.word', 'notes'],
  ['com.apple.notes', 'notes'],
])

const CONSOLE_WINDOW_CLASSES = new Set([
  'consolewindowclass',
  'cascadia_hosting_window_class',
  'mintty',
  'virtualconsoleclass',
])

// i18n-allow-start: local browser window-title matching for known web apps (never displayed to users)
const BROWSER_SITE_CONTEXT: ReadonlyMap<string, NonNeutralContext> = new Map<string, NonNeutralContext>([
  // Email
  ['gmail', 'email'],
  ['google mail', 'email'],
  ['outlook', 'email'],
  ['outlook web', 'email'],
  ['outlook mail', 'email'],
  ['proton mail', 'email'],
  ['protonmail', 'email'],
  ['fastmail', 'email'],
  ['yahoo mail', 'email'],
  ['icloud mail', 'email'],
  ['zoho mail', 'email'],
  ['hey', 'email'],
  ['superhuman', 'email'],
  ['tuta mail', 'email'],
  ['qq mail', 'email'],
  ['qq邮箱', 'email'],
  ['网易邮箱', 'email'],
  ['163网易免费邮', 'email'],
  ['126网易免费邮', 'email'],

  // Chat
  ['slack', 'chat'],
  ['discord', 'chat'],
  ['microsoft teams', 'chat'],
  ['teams', 'chat'],
  ['whatsapp', 'chat'],
  ['telegram', 'chat'],
  ['telegram web', 'chat'],
  ['messenger', 'chat'],
  ['wechat', 'chat'],
  ['微信网页版', 'chat'],
  ['google chat', 'chat'],
  ['zulip', 'chat'],
  ['mattermost', 'chat'],
  ['element', 'chat'],

  // Coding & AI coding tools
  ['github', 'coding'],
  ['github codespaces', 'coding'],
  ['gitlab', 'coding'],
  ['bitbucket', 'coding'],
  ['gitee', 'coding'],
  ['codeberg', 'coding'],
  ['claude', 'coding'],
  ['claude code', 'coding'],
  ['codex', 'coding'],
  ['lody', 'coding'],
  ['cursor', 'coding'],
  ['replit', 'coding'],
  ['codesandbox', 'coding'],
  ['stackblitz', 'coding'],
  ['jupyter', 'coding'],
  ['jupyterlab', 'coding'],
  ['google colab', 'coding'],
  ['visual studio code', 'coding'],
  ['vscode.dev', 'coding'],
  ['github.dev', 'coding'],
  ['stack overflow', 'coding'],

  // Notes & documents
  ['notion', 'notes'],
  ['google docs', 'notes'],
  ['microsoft word', 'notes'],
  ['onenote', 'notes'],
  ['evernote', 'notes'],
  ['confluence', 'notes'],
  ['coda', 'notes'],
  ['obsidian', 'notes'],
  ['craft', 'notes'],
  ['google keep', 'notes'],
  ['icloud notes', 'notes'],
  ['hackmd', 'notes'],
  ['dropbox paper', 'notes'],
  ['语雀', 'notes'],
  ['flomo', 'notes'],
  ['wolai', 'notes'],
])

const NON_PROSE_FIELD_PATTERN = /\b(?:omnibox|urlbar|address[\s_-]*bar|location[\s_-]*bar|search[\s_-]*box|search[\s_-]*bar|search[\s_-]*input|find[\s_-]*input|find[\s_-]*bar|filter[\s_-]*input)|address and search bar|地址和搜索栏|地址栏|搜索框/i
// i18n-allow-end

const BROWSER_TITLE_SUFFIX = /\s*[-–—|]\s*(?:google chrome|microsoft\s*edge|mozilla firefox|brave|vivaldi|opera(?:\s+gx)?|arc|zen browser|waterfox|librewolf|floorp|thorium|chromium|safari)(?:\s*[-–—]\s*(?:inprivate|incognito|guest|profile\s+\d+|personal|work|.+))?$/i
const BROWSER_PROFILE_SUFFIX = /\s*[-–—]\s*(?:profile\s+\d+|personal|work|inprivate|incognito|guest)\s*$/i
const LEADING_UNREAD_BADGE = /^(?:\(\d+\+?\)|\[\d+\+?\]|[•*●])\s*/
const TITLE_SEGMENT_SPLIT = /\s+(?:[-–—|·])\s+/

function normalizeProcessStem(processName: string | undefined): string {
  if (typeof processName !== 'string') return ''
  const trimmed = processName.trim()
  if (!trimmed) return ''
  const base = trimmed.slice(Math.max(trimmed.lastIndexOf('\\'), trimmed.lastIndexOf('/')) + 1).toLowerCase()
  return base.endsWith('.exe') ? base.slice(0, -4) : base
}

/** True when the focused control is a URL bar, omnibox, or search/filter box rather than a writing field. */
function isNonProseField(app: ActiveAppContext): boolean {
  const controlType = typeof app.controlType === 'string' ? app.controlType.trim().toLowerCase() : ''
  if (controlType === 'search' || controlType === 'searchbox') return true

  const candidates = [app.automationId, app.focusedName, app.focusClass]
  for (const raw of candidates) {
    if (typeof raw !== 'string' || !raw.trim()) continue
    if (NON_PROSE_FIELD_PATTERN.test(raw)) return true
  }
  return false
}

function stripBrowserChrome(title: string): string {
  let clean = title.trim()
  clean = clean.replace(BROWSER_TITLE_SUFFIX, '').trim()
  clean = clean.replace(BROWSER_PROFILE_SUFFIX, '').trim()
  return clean
}

function normalizeSiteToken(segment: string): string {
  return segment.replace(LEADING_UNREAD_BADGE, '').trim().toLowerCase()
}

function detectBrowserSiteContext(windowTitle: string | undefined): WritingContext {
  if (typeof windowTitle !== 'string' || !windowTitle.trim()) return 'neutral'
  const pageTitle = stripBrowserChrome(windowTitle)
  if (!pageTitle) return 'neutral'

  const exact = BROWSER_SITE_CONTEXT.get(normalizeSiteToken(pageTitle))
  if (exact) return exact

  const segments = pageTitle
    .split(TITLE_SEGMENT_SPLIT)
    .map(normalizeSiteToken)
    .filter(Boolean)
  if (segments.length === 0) return 'neutral'

  // Only inspect leading and trailing site segments so page topics like
  // "Why I switched from Gmail - Hacker News" never match as email.
  const endpoints = segments.length === 1 ? [segments[0]] : [segments[0], segments[segments.length - 1]]
  const matched = new Set<NonNeutralContext>()
  for (const token of endpoints) {
    const found = BROWSER_SITE_CONTEXT.get(token)
    if (found) matched.add(found)
  }

  return matched.size === 1 ? [...matched][0] : 'neutral'
}

/**
 * Classify the active target on this PC into a coarse writing category.
 * Unknown, ambiguous, missing, password, or address/search fields return 'neutral'.
 */
export function detectWritingContext(app: ActiveAppContext | null | undefined): WritingContext {
  if (!app || app.isPassword) return 'neutral'
  if (isNonProseField(app)) return 'neutral'

  const stem = normalizeProcessStem(app.processName)
  if (stem) {
    if (BROWSER_PROCESSES.has(stem)) {
      return detectBrowserSiteContext(app.windowTitle)
    }
    const byProcess = PROCESS_CONTEXT.get(stem)
    if (byProcess) return byProcess
  }

  const bundleId = typeof app.bundleId === 'string' ? app.bundleId.trim().toLowerCase() : ''
  if (bundleId) {
    const byBundle = BUNDLE_ID_CONTEXT.get(bundleId)
    if (byBundle) return byBundle
  }

  const windowClass = typeof app.windowClass === 'string' ? app.windowClass.trim().toLowerCase() : ''
  if (windowClass && CONSOLE_WINDOW_CLASSES.has(windowClass)) {
    return 'coding'
  }

  return 'neutral'
}
