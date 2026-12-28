import { describe, expect, it } from 'vitest'
import type { ActiveAppContext } from '@/types/appContext'
import { detectWritingContext, type WritingContext } from '../index'

describe('detectWritingContext', () => {
  it.each<[string, ActiveAppContext | null | undefined, WritingContext]>([
    // Missing, unknown, ambiguous, and password fields -> neutral
    ['null app context', null, 'neutral'],
    ['undefined app context', undefined, 'neutral'],
    ['empty object', {}, 'neutral'],
    ['unknown executable', { processName: 'SomeRandomApp.exe', windowTitle: 'Workspace' }, 'neutral'],
    ['generic Notepad stays neutral', { processName: 'notepad.exe', windowTitle: 'Untitled - Notepad' }, 'neutral'],
    ['ambiguous suite Feishu', { processName: 'Feishu.exe', windowTitle: 'Project Q4' }, 'neutral'],
    ['Excel spreadsheet', { processName: 'EXCEL.EXE', windowTitle: 'Budget.xlsx' }, 'neutral'],
    ['password field in Outlook', { processName: 'OUTLOOK.EXE', windowTitle: 'Inbox', isPassword: true }, 'neutral'],
    ['password field in VS Code', { processName: 'Code.exe', windowTitle: 'secrets.env', isPassword: true }, 'neutral'],

    // Terminals and shells -> coding
    ['Windows Terminal', { processName: 'WindowsTerminal.exe', windowTitle: 'PowerShell' }, 'coding'],
    ['wt.exe', { processName: 'wt.exe' }, 'coding'],
    ['cmd.exe', { processName: 'cmd.exe' }, 'coding'],
    ['PowerShell 7', { processName: 'pwsh.exe' }, 'coding'],
    ['PowerShell 5', { processName: 'powershell.exe' }, 'coding'],
    ['Alacritty', { processName: 'alacritty.exe' }, 'coding'],
    ['WezTerm', { processName: 'wezterm-gui.exe' }, 'coding'],
    ['Git Bash mintty', { processName: 'mintty.exe' }, 'coding'],
    ['Console window class fallback', { processName: 'custom-shell.exe', windowClass: 'ConsoleWindowClass' }, 'coding'],

    // Code editors and IDEs -> coding
    ['VS Code', { processName: 'Code.exe', windowTitle: 'index.ts - Simple-Say-Type' }, 'coding'],
    ['Visual Studio', { processName: 'devenv.exe' }, 'coding'],
    ['IntelliJ IDEA', { processName: 'idea64.exe' }, 'coding'],
    ['PyCharm', { processName: 'pycharm64.exe' }, 'coding'],
    ['RustRover', { processName: 'rustrover64.exe' }, 'coding'],
    ['Zed', { processName: 'zed.exe' }, 'coding'],
    ['Neovim', { processName: 'nvim.exe' }, 'coding'],
    ['Sublime Text', { processName: 'sublime_text.exe' }, 'coding'],
    ['Windsurf', { processName: 'Windsurf.exe' }, 'coding'],
    ['full path in processName', { processName: 'C:\\Program Files\\VS Code\\Code.exe' }, 'coding'],

    // AI coding tools -> coding
    ['Lody desktop', { processName: 'Lody.exe', windowTitle: 'Simple Say Type' }, 'coding'],
    ['Claude desktop', { processName: 'Claude.exe', windowTitle: 'Claude' }, 'coding'],
    ['Codex desktop', { processName: 'Codex.exe', windowTitle: 'Codex' }, 'coding'],
    ['Cursor', { processName: 'Cursor.exe', windowTitle: 'clientAiPolish.ts' }, 'coding'],
    ['Kiro', { processName: 'Kiro.exe' }, 'coding'],
    ['OpenCode', { processName: 'opencode.exe' }, 'coding'],
    ['Trae', { processName: 'Trae.exe' }, 'coding'],

    // Chat apps -> chat
    ['WeChat (Weixin.exe)', { processName: 'Weixin.exe', windowTitle: 'WeChat' }, 'chat'],
    ['WeChat (WeChat.exe)', { processName: 'WeChat.exe' }, 'chat'],
    ['QQ', { processName: 'QQ.exe' }, 'chat'],
    ['WeCom', { processName: 'WXWork.exe' }, 'chat'],
    ['DingTalk', { processName: 'DingTalk.exe' }, 'chat'],
    ['Slack', { processName: 'slack.exe', windowTitle: '#general' }, 'chat'],
    ['Discord', { processName: 'Discord.exe' }, 'chat'],
    ['Telegram', { processName: 'Telegram.exe' }, 'chat'],
    ['Microsoft Teams', { processName: 'ms-teams.exe' }, 'chat'],
    ['WhatsApp', { processName: 'WhatsApp.exe' }, 'chat'],
    ['Signal', { processName: 'Signal.exe' }, 'chat'],

    // Email clients -> email
    ['Classic Outlook', { processName: 'OUTLOOK.EXE', windowTitle: 'RE: Budget' }, 'email'],
    ['New Outlook', { processName: 'olk.exe', windowTitle: 'Mail' }, 'email'],
    ['Thunderbird', { processName: 'thunderbird.exe' }, 'email'],
    ['Foxmail', { processName: 'Foxmail.exe' }, 'email'],
    ['Proton Mail', { processName: 'Proton Mail.exe' }, 'email'],

    // Notes apps -> notes
    ['Obsidian', { processName: 'Obsidian.exe', windowTitle: 'Daily Notes' }, 'notes'],
    ['Notion', { processName: 'Notion.exe', windowTitle: 'Product Spec' }, 'notes'],
    ['OneNote', { processName: 'ONENOTE.EXE' }, 'notes'],
    ['Logseq', { processName: 'Logseq.exe' }, 'notes'],
    ['Typora', { processName: 'Typora.exe' }, 'notes'],
    ['Word', { processName: 'WINWORD.EXE', windowTitle: 'Report.docx' }, 'notes'],

    // Browser tabs with known sites
    ['Chrome Gmail', { processName: 'chrome.exe', windowTitle: 'Inbox (3) - alice@example.com - Gmail - Google Chrome' }, 'email'],
    ['Edge Outlook Web', { processName: 'msedge.exe', windowTitle: 'Mail - Bob - Outlook - Personal - Microsoft Edge' }, 'email'],
    ['Chrome QQ Mail', { processName: 'chrome.exe', windowTitle: '收件箱 - QQ邮箱 - Google Chrome' }, 'email'],
    ['Edge Slack Web', { processName: 'msedge.exe', windowTitle: '(4) #eng | Acme - Slack - Microsoft Edge' }, 'chat'],
    ['Chrome Discord Web', { processName: 'chrome.exe', windowTitle: 'Discord | #dev | Community - Google Chrome' }, 'chat'],
    ['Firefox WhatsApp Web', { processName: 'firefox.exe', windowTitle: '(2) WhatsApp — Mozilla Firefox' }, 'chat'],
    ['Firefox GitHub PR', { processName: 'firefox.exe', windowTitle: 'Fix timeout · org/repo · GitHub — Mozilla Firefox' }, 'coding'],
    ['Chrome Claude Web', { processName: 'chrome.exe', windowTitle: 'Refactor parser - Claude - Google Chrome' }, 'coding'],
    ['Chrome Lody Web', { processName: 'chrome.exe', windowTitle: 'Session - Lody - Google Chrome' }, 'coding'],
    ['Chrome Codex Web', { processName: 'chrome.exe', windowTitle: 'Tasks - Codex - Google Chrome' }, 'coding'],
    ['Edge Notion Web', { processName: 'msedge.exe', windowTitle: 'Q1 Roadmap – Notion - Microsoft Edge' }, 'notes'],
    ['Chrome Google Docs', { processName: 'chrome.exe', windowTitle: 'Design Doc - Google Docs - Google Chrome' }, 'notes'],
    ['Chrome Yuque', { processName: 'chrome.exe', windowTitle: '周报 - 语雀 - Google Chrome' }, 'notes'],

    // Browser anti-false-positive & ambiguity rules
    ['article mentioning Gmail on Hacker News', { processName: 'chrome.exe', windowTitle: 'Why I left Gmail - Hacker News - Google Chrome' }, 'neutral'],
    ['Google Search for GitHub', { processName: 'chrome.exe', windowTitle: 'GitHub API docs - Google Search - Google Chrome' }, 'neutral'],
    ['YouTube video about Claude', { processName: 'chrome.exe', windowTitle: 'Claude coding tips - YouTube - Google Chrome' }, 'neutral'],
    ['New Tab', { processName: 'msedge.exe', windowTitle: 'New tab - Microsoft Edge' }, 'neutral'],
    ['Ambiguous browser title matching two categories', { processName: 'chrome.exe', windowTitle: 'GitHub - Slack - Google Chrome' }, 'neutral'],

    // Non-prose field categories (omnibox / URL bar / search box) -> neutral
    ['Chrome omnibox on Gmail', { processName: 'chrome.exe', windowTitle: 'Inbox - Gmail - Google Chrome', automationId: 'OmniboxViewViews' }, 'neutral'],
    ['Edge address and search bar on GitHub', { processName: 'msedge.exe', windowTitle: 'org/repo - GitHub - Microsoft Edge', focusedName: 'Address and search bar' }, 'neutral'],
    ['Chinese address bar on Notion', { processName: 'chrome.exe', windowTitle: 'Spec - Notion - Google Chrome', focusedName: '地址和搜索栏' }, 'neutral'],
    ['Firefox urlbar on Slack', { processName: 'firefox.exe', windowTitle: '#eng - Slack — Mozilla Firefox', automationId: 'urlbar-input' }, 'neutral'],
    ['SearchBox control inside Outlook', { processName: 'OUTLOOK.EXE', windowTitle: 'Inbox', controlType: 'SearchBox' }, 'neutral'],
  ])('%s -> %s', (_label, app, expected) => {
    expect(detectWritingContext(app)).toBe(expected)
  })
})
