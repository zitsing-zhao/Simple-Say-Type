# Simple Say Type design guideline

Version 2, 2026-12-30, written against 0.4.0-alpha.5. New since version 1: Palatino Linotype, no small explanatory text, indented group labels, no scroll bar.

This says how the app should look, behave and speak, and how to extend it. It describes the target. The app follows it in part; [section 12](#12-what-to-change-in-the-app) lists what is left.

- **To see the design:** open [design/reference.html](design/reference.html) in Edge or Chrome. It holds the exact colors and sizes, all four tabs in light and dark, every state of the floating bar, and a contrast table measured from its own values.
- **When this document and the reference page disagree** on a value, the reference page is right. On a rule, this document is right.
- **Must** marks a rule with no exceptions. Everything else can be broken for a reason that you write down next to the code.

**Contents:** [1 Decisions](#1-decisions) · [2 Principles](#2-principles) · [3 Color](#3-color) · [4 Type, space and shape](#4-type-space-and-shape) · [5 Settings window](#5-settings-window) · [6 Parts](#6-parts) · [7 Floating bar](#7-floating-bar) · [8 Words](#8-words) · [9 Privacy and money](#9-privacy-and-money) · [10 Access for everyone](#10-access-for-everyone) · [11 Building and extending](#11-building-and-extending) · [12 What to change in the app](#12-what-to-change-in-the-app) · [13 Sources](#13-sources)

![The four Settings tabs in light mode](design/images/settings-light.png)

## 1. Decisions

The owner chose these on 2026-12-30, after seeing pictures:

| Decision | Chosen | Not chosen |
|---|---|---|
| Look | **Soft and colored:** tinted green surfaces, large round corners, colored buttons | Neutral gray like Windows Settings; today's paper and red |
| Floating bar | **Always dark**, showing a red dot, sound wave and time, with words only when needed | Following Windows light or dark; always saying "Listening" |
| Rare options | **Folded under Advanced** at the end of each tab | Everything visible; a fifth tab |
| Typeface | **Palatino Linotype** | Segoe UI |
| Explanations | **No small text under titles or sentences** | A gray line under each title |
| Group labels | **Indented**, in line with the text inside the group | In line with the group's outer edge |
| Scroll bar | **Never drawn** | A thin bar |

These follow from them, and are easy to change if you disagree:

- The floating bar has fully round ends, to match the buttons.
- The caption box and the result card are always dark too, because they appear together with the bar.
- The app has one mark: a white sound wave on green, in the title bar, the tray and the app icon. `client/scripts/make-icons.py` draws every size.
- The "Dictionary" tab is called **Vocabulary**, as in the README.

## 2. Principles

When two rules conflict, the earlier principle wins.

1. **Never lose what was said.** Every path ends with text at the cursor, text the user can copy, or a clear statement that nothing was recorded.
2. **Stay out of the way.** People look at the app they are writing in, not at this one. The bar never takes focus and never covers more than it needs. When dictation works, the inserted text is the only confirmation.
3. **Show the true state.** The dot turns red only when the microphone delivers sound. "On" is never shown for something that is not in use.
4. **Say where the words go.** Whether speech stays on this PC, goes to another company or costs money is clear before it happens, in plain words. The choice itself says it: "On this PC" or "Qwen".
5. **Everyday things first.** Choose a good default, then fold the option away. The app carries the complexity, not the user (Tesler's Law).
6. **Behave like Windows, look like ourselves.** Controls, keys and light or dark mode work as in other Windows apps (Jakob's Law). Color and shape are ours.

## 3. Color

Names are the CSS variables the app already uses. Their values are in the reference page. Use a color for its job, never because the shade fits.

| Variable | Job |
|---|---|
| `--background` | The window |
| `--card` | Groups of rows |
| `--panel` | The status block at the top of Dictation. Nothing else |
| `--input-bg` | Fields, menus and key caps |
| `--foreground` | Text |
| `--muted-foreground` | Tabs that are not current, values that cannot be changed, placeholders, the second line in Vocabulary. Not on `--panel` |
| `--divider` | Lines between rows. Decoration only |
| `--input-border` | The edge of anything that can be operated |
| `--primary`, `--primary-foreground` | The main button, switches that are on, the chosen style, the line under the current tab |
| `--ring` | Keyboard focus |
| `--success-strong`, `--warning-strong`, `--destructive-strong` | Status text and icons |
| `--overlay-*` | The floating bar, captions and result card. Same values in light and dark mode |

**Rules**

- **Green is for "you can press this" and "this is on or working".** Do not color plain text, icons or titles green to make them prettier.
- **Red is for recording and for problems.** Recording red (`--overlay-recording`) appears only in the floating bar. Red **must not** be used for selection, branding or ordinary buttons.
- **Color never works alone.** Every status has its own icon shape and words. This matters more than usual here, because green and red are the pair that color-blind people most often confuse.
- **One filled green button at most** is visible in a tab. If everything is emphasized, nothing is.
- **Contrast must be** at least 4.5:1 for text, and 3:1 for icons, control edges and the focus ring. Disabled controls are exempt.
- **Surfaces separate by tint, not shadow.** Inside the window nothing has a shadow. Shadows belong to things that float: menus, dialogs, the bar.
- No gradients, transparency effects or pure black.

**States.** Hover adds 8% of the text color on top; pressed adds 12%. Focus is a 2 px ring with a 2 px gap. Disabled is 50% opacity. A state never changes the size of a control.

## 4. Type, space and shape

**Type.** One typeface everywhere, in Settings and on the floating bar: **Palatino Linotype**. It comes with Windows, so the app uses the installed font and does not ship a copy. It has no Chinese characters. Those come from Noto Serif SC where it is installed, because its strokes match, and otherwise from Microsoft YaHei UI. The full list is `--font` in the reference page. No monospace, including for the version number and the timer.

| Size / line | Weight | Used for |
|---|---|---|
| 12 / 16 | 400 | Key caps, and the second line in Vocabulary. Nothing else |
| 14 / 20 | 400 | Row titles, controls, messages, body text. The default |
| 14 / 20 | 700 | Group labels, terms, current tab, main button, status title |
| 14 / 24 | 400 | Captions and the transcript, which mix Chinese and English |
| 20 / 28 | 700 | A dialog, first-run or empty-list title. At most one on screen |

- Only weights 400 and 700. Palatino Linotype has no others, so 600 would silently become 700.
- **There are two levels of text, not three:** a bold label and normal text. Do not add a smaller, grayer level to explain them. [Section 5](#5-settings-window) says where explanations go instead.
- Nothing smaller than 12, and nothing bold smaller than 14.
- Italics are not used. Chinese has none, and slanted Chinese is hard to read.
- Sentence case everywhere. No capitals for emphasis, and no changed letter spacing.
- Numbers that change in place keep a fixed width, so nothing next to them moves. The digits of Palatino Linotype already have equal widths.
- Wrap rather than cut off. If text must be cut, end it with "…" and make the full text reachable.

**Space.** Use 4, 8, 12, 16, 20, 24 and 32 px.

| Where | px |
|---|---|
| Window side margin | 20 |
| Between groups | 16, or 12 without a label |
| Label to its group | 8 below it, and **16 in from the group's edge**, so the label starts where the row titles start |
| Inside a row | 8 above and below, 16 left and right |
| Divider | 16 in from both edges, as wide as the row's content |
| Row height | 52 or more; Advanced 44 |
| Buttons, menus and fields | 32 high |
| Icon buttons | 32 × 32, with a 16 px icon |

Related things sit closer together than unrelated ones, and share one background (Laws of Proximity and Common Region). Anything clickable is at least 32 px high. An icon at the end of a row lines up by its drawing, not by its 32 px area. 32 px is above the 24 px Vercel asks for and the 28 px Apple uses as its default on the Mac.

**Shape.**

| Radius | Used for |
|---|---|
| 4 | Key caps |
| 10 | Fields, menus |
| 16 | Groups, status block, captions, result card, dialogs |
| Full | Buttons, switches, the style choice, the floating bar |

The shape says what a thing is: round ends can be pressed, 10 px corners hold a value, 16 px corners contain other things.

**Icons.** Lucide, 16 px, 1.75 px line. Use one only for a status, for a well-known action where words do not fit, for a link that leaves the app, or for something that opens in place. Do not put a decorative icon on every row.

**Motion.** People dictate dozens of times a day, so motion is short and never delays anything.

| What | Time |
|---|---|
| Hover, press | 100 ms |
| Switch, style choice | 150 ms |
| Advanced opening | 200 ms |
| Floating bar appearing, changing and leaving | At once |
| Changing tabs | None |

Easing is `cubic-bezier(.2, 0, 0, 1)`. Animate opacity and position only. No bouncing, and nothing that repeats except the wave and the working ring. Text insertion **must not** wait for an animation. When Windows animation effects are off, things appear and disappear at once, and the working ring stands still.

## 5. Settings window

440 × 640 px by default, and never smaller than 400 × 520. Every tab should fit the default size with Advanced closed. If a new option breaks that, move something into Advanced first.

**Scrolling.** The app **must not** draw a scroll bar, in any window. Only Vocabulary is expected to grow longer than the window, or a tab with Advanced open. It then scrolls with the wheel, the touchpad and the keyboard, under the tabs, which stay in place. Because no bar says that there is more, a row has to be cut through at the lower edge. At the default size this is the ninth term. Never solve a layout problem by letting a tab scroll.

**Frame**

- Title bar 44 px: mark, name, minimize, close.
- Four tabs, 40 px, each one noun: **Dictation, Polish, Vocabulary, General**. The line is as wide as the word. A dot on a tab means it needs attention.
- The tab is the title, so the page does not repeat it in large letters. Keep a hidden `h1` for screen readers.
- No footer. The version and source links are under General.
- Settings opens on Dictation, or on the tab with a problem if there is one.

**What goes where.** Rows are in order of how often people need them.

| Tab | Always visible | Under Advanced |
|---|---|---|
| Dictation | Status block. Shortcuts: Dictate, Edit selected text. Speech: Microphone, Recognize speech, and the key while Qwen is used | Native capture, only while low-memory mode is off: that mode always captures natively |
| Polish | Style, with one sentence on what the chosen style does. AI provider: Provider, API key, Connection. The API address and the model, if the provider is Custom | Model, paid backup |
| Vocabulary | Number of terms, Add term, the list | Nothing |
| General | Start with Windows. About: version, SayIt, source code | Low-memory mode, unload speech model |

**Status block.** It answers one question: can I dictate now?

| State | Title | Next line | Action |
|---|---|---|---|
| Ready | Ready | Tap or hold `Right Alt` and speak. `Esc` cancels. | None |
| Checking | Checking the speech model | None | None |
| No model | One download to start | Speech model, 241 MB, once. Then it works offline. | Download |
| Downloading | Downloading, 62% | A progress bar | None yet |
| Failed | The download did not finish | The reason, if known | Try again |

It names the key the user has chosen. Two lines at most, both at normal size. Where speech is recognized is not repeated here, because the Recognize speech menu below says it.

**Rows**

- Title on the left, control on the right, on one line. **No explanatory line under either.**
- A result that belongs to a control stands beside it: "✓ Saved" before Replace, "✓ Works" before Test.
- A menu shows what is really used. If Qwen is chosen but cannot be used yet, the menu does not say "Qwen".
- Every row has a control, a link or a value someone may need to report, such as the version. "Appearance: follows Windows" has none of these, so it goes away.
- Menus in one tab share the same width and right edge.
- If an option needs another one, offer to turn that on right there. Qwen needs low-memory mode, so choosing Qwen says so and has the button; it does not send people to General.

**Where explanations go.** Removing the small text must not hide anything people need. Each kind has its place, always at normal size:

| What it says | Where it goes |
|---|---|
| What the option is | In its title, or in the words of the menu. If people still don't understand, rename it |
| It costs money or sends data | In the step that turns it on, [section 9](#9-privacy-and-money) |
| It needs a restart | In a message with **Restart now**, after it was switched |
| It is not working, or something else was used instead | In a problem message with the button that fixes it |
| It works, it is saved, it is the default | Nowhere, or as one word beside the control |
| How it works inside | In the README |

**Vocabulary.** Each term has two lines: the word in bold, then `Heard as “Cloud, Clawed” · Use context` in the small size. Apart from key caps, this is the only small text in the window. It stays because it is the user's own data and the reason to open the list. Without other spellings, the term has one line. A pencil is the only button. It opens the term in place, with Save, Cancel and Remove.

**Advanced**

- One row at the end of the tab's settings. It opens in place and pushes the rest down. It starts closed each time Settings opens.
- If a folded option costs money, sends data somewhere new or is not working, the closed row says so on its right side in a few words: "Paid backup on". The amounts are inside. Nothing important is ever hidden there.
- An unfinished feature has "(experimental)" after its name.
- An option leaves Advanced only when most people need it. If almost nobody does, delete it.

**First run.** Three steps, each skippable except the first: download the speech model; try it in a box in the window; add a key for polish. Don't show a tour, and don't ask for an API key before the first dictation has worked.

The steps take the place of the status block, and Advanced stays away until they are over, so the tab still fits. Only dictated text moves the box to the next step, not typed text. The words stay in the box, because they are the proof. Skipping the box ends the first run: it never leads to the question for a key. Whoever already has the speech model never sees it.

## 6. Parts

![Buttons, switches, menus and fields in every state](design/images/parts.png)

| Part | Use it for | Rules |
|---|---|---|
| Main button | The one thing this tab is for | One per tab. Verb and noun: "Add term" |
| Outline button | Other actions | "Replace", "Test" |
| Text button | Cancel, Dismiss | Always next to another button |
| Red outline button | Something that cannot be undone | Never the default, never filled |
| Switch | On or off, working at once | Never next to a Save button. The title names the thing, not the action: "Start with Windows" |
| Style choice | 2 to 3 short options worth comparing | Otherwise use a menu |
| Menu | 3 or more options, or long names | Two alternatives such as "On this PC" and "Qwen" are also a menu, because neither is "off" |
| Text field | Free text | A label above it. No help text below it; only a problem appears there, at normal size. The placeholder is an example, never the label |
| Key cap | A key to press | One per combination: `Ctrl + Win`. Windows names |
| Problem message | Something is wrong in this tab | At the top or next to the cause. Icon, words, one button that fixes it. Stays until fixed |
| Undo message | Something was just deleted | "Kubernetes removed" and **Undo**, for 8 seconds, in the place where it was |
| Dialog | A decision that must come first | Avoid. Esc and Cancel always close it |
| Tooltip | The name of an icon button | Never holds information that is found nowhere else |

**Saving.** Switches, menus and the style choice save at once and say nothing. Text fields save on Enter or when you leave them, and show a problem then, not while typing. API keys have a Save button, because pasting a secret should be deliberate.

**Forgive input.** Trim spaces around pasted keys and addresses. Accept "2", "2.0" and "$2.00" as an amount.

**Waiting.** Under 300 ms show nothing. After that, show a ring in the button that was pressed and keep its label. Show a percentage whenever it is known. Every wait ends in a result or an error.

**Empty lists.** One line on what goes here, one real example, one button.

**Deleting.** Prefer Undo to "Are you sure?". Ask first only where undoing is impossible, such as removing a saved key. The question then takes the place of the row, says what is lost, and starts on Cancel.

## 7. Floating bar

![The floating bar in every state](design/images/floating-bar.png)

This is the most used part of the app. It is 36 px high and stays where it is today: centered near the bottom of the screen where the dictation started.

| State | Shows | Leaves |
|---|---|---|
| Starting | Gray ring, flat wave, 0:00. After 400 ms: ring and "Starting microphone" | When sound arrives |
| Listening | Red dot, moving wave, time | When the user stops |
| Editing selected text | The same, with "Edit" after the dot | When the user stops |
| Needs attention | Red dot, wave, and the hint in amber | When it is solved |
| Last minute | Time becomes "0:45 left" in amber | At the limit |
| Working | Ring and one word: Finishing, Polishing or Editing | When text is inserted |
| Inserted | Nothing. The bar goes away | At once |
| Canceled, nothing heard | The words, no icon | 1.5 s |
| Problem | Red icon and the words | 5 s |
| Text not inserted | The result card | When the user closes it |

**Rules**

- It answers a key press within 100 ms, even if the microphone needs longer. Beyond 400 ms people notice waiting (Doherty Threshold).
- Starting and Listening **must** look different without relying on color: ring or dot, flat or moving. Otherwise people start talking too early and lose words.
- One line, and at most about 40 characters. A longer explanation belongs in Settings, on the tab where it can be fixed.
- The width may change between states. It must not change while listening.
- One thing at a time. A new message replaces the old one; messages never queue or stack.
- It never takes focus. Clicks pass through it, except on the result card.
- No logo, no tips, no praise, no announcements.

**Captions.** Shown above the bar with an 8 px gap, 440 px wide, 14/24 text, at most three lines. The box appears with the first words. New words appear at the end and older lines move up. Words already shown should change as little as possible. No colored edge.

**Result card.** Shown only when text could not be inserted, or when that is uncertain. The title says which: "Not inserted" or "Check whether it was inserted". One line says why. Then the text, then Close and **Copy**. If the app gave no confirmation, "Inserted, don’t show again" stands at the left. It stays until closed or copied. Copy always copies everything, even if the card shows only the beginning. If a button fails, the line under the title says so in red.

**Drawing it twice.** The bar exists in the web overlay (`client/src/overlay/`) and the native one (`client/src-tauri/src/overlay_native/`). Both **must** look the same. The native one can draw filled shapes, lines, circles, quarter circles and text, so stay with those: no blur, no images. To compare them, export the native pictures with the ignored test `overlay_native::evidence::shots` (`SST_OVERLAY_SHOTS=<folder>`).

## 8. Words

The app speaks like a competent colleague: short, calm, exact. US English, sentence case.

**One name for each thing**

| Say | Not |
|---|---|
| Dictate, dictation | Transcribe, voice typing, hands-free |
| Edit selected text | Voice Edit, Edit by voice, Edit selection, Revise |
| Polish | AI cleanup, AI proofreading |
| Raw, Light, Smart | Smart Natural |
| Vocabulary, term | Dictionary, hotword |
| On this PC | Local, offline model |
| Speech model | ASR, engine |
| Qwen | Cloud speech, except where several services are meant |

**How to write**

- Start with what the user wants, not with how the app works.
- "You" for the user. No "we". No "please", "sorry" or "oops".
- Buttons are verbs. Labels are nouns. A full sentence ends with a period; a label or a single word does not.
- "…" only for text that was cut off and for a menu item that asks for more. Not after "Polishing".
- Numbers as digits, with units: 241 MB, 10 minutes, $2.00, 0:45 left.
- Write the title so that it needs no explanation: "Unload speech model after: 10 minutes", not "Idle unload" with a sentence below it.

**When something goes wrong:** what happened, what it means for the text, what to do. Leave out any part that is obvious. If the cause is unknown, say so.

| Today | Better |
|---|---|
| Recording interrupted. Nothing was inserted. Please say it again. | Recording was interrupted. Say it again. |
| Microphone unavailable. Check Settings. | Microphone not available. Check Settings. |
| Add an API key in Settings to edit text by voice | Editing needs an API key |
| Select some text first, then tap or hold the key and speak | Select text first, then speak |
| Could not complete the action. Please try again. (when Copy fails) | Not copied. Another app may be using the clipboard. |
| Groq rejected the last request. Check that its API key is still valid. | Groq did not accept the API key. Dictation still works, without polish. |

## 9. Privacy and money

An option that sends data to a new company or can cost money takes **two steps**:

1. Choosing it opens a short text with four facts: what is sent, to whom and where, whether it may be kept, and that it costs money.
2. A button with the name of the thing turns it on: "Use Qwen", "Use paid backup". Until then nothing changes.

Afterwards:

- The state stays visible where the option is: the menu says "Qwen", and the closed Advanced row says "Paid backup on". "Recognize speech: Qwen" covers dictation and editing selected text.
- If the app falls back to something else, it says so in Settings, with the reason. It does not interrupt dictation to say it.
- A money limit shows the amount used and the limit together.
- A saved key is never shown again, not even partly. The row says "✓ Saved". The step in which it is entered says where it is kept.
- Don't use a shield, a lock or words like "secure" as decoration. State facts.

## 10. Access for everyone

Each of these **must** hold before a change is finished:

- Everything in Settings works with the keyboard alone, in reading order, with a visible focus ring. Arrow keys move between tabs and between styles.
- Every control has a name that a screen reader can say. Icon buttons name the action and the thing: "Edit Kubernetes".
- Moving the keyboard focus scrolls the focused control into view. This matters more because no scroll bar is drawn.
- Changes that happen by themselves (download progress, test result, problems) are announced politely.
- Nothing is cut off or unreachable at 400 × 520, at 150% and 200% display scaling, and with Windows text size at 150%.
- With a Windows contrast theme, all text, edges and the focus ring remain visible, and none of our own colors is left. Settings and the bar then use the user's colors: window, text, selection and disabled text. Whatever only a background showed gets an edge, and a choice (style, switch, main button) gets the selection color. The bar is then not always dark.
- With Windows animation effects off, nothing moves except the sound wave.
- Problems on the bar stay 5 seconds, and any that needs action can also be read later in Settings.

## 11. Building and extending

**Where things live**

| What | Where |
|---|---|
| Approved values | `docs/design/reference.html` |
| Settings colors and layout | `client/src/simple/simple.css` |
| Bar, web version | `client/src/overlay/overlay.css` |
| Bar, native version | the palette in `client/src-tauri/src/overlay_native/draw.rs` |
| Screens | `client/src/simple/` |
| Shared parts | `client/src/components/ui/`. Their look in this app is set in `simple.css` |
| App and tray icons | `client/scripts/make-icons.py` |

`client/src/features/settings/`, `pages/` and most of `themes/` come from SayIt and are not on screen in this app. Don't copy their style, and don't restyle them.

The same colors exist four times: in the reference page, in `simple.css` as HSL for Tailwind, in `overlay.css`, and in Rust. `client/src/simple/designValues.test.ts` fails when they differ, or when a style sheet uses another typeface, size or weight.

**Libraries**

- **Plain HTML first.** Buttons, switches, radio buttons and menus are native elements with our CSS. The browser then handles keyboard and screen readers. A native menu needs its background and text color set explicitly, or it can be unreadable in dark mode on Windows.
- **Base UI for what HTML does badly:** dialogs, tooltips, a searchable list. Add `@base-ui/react` when the first of these is needed. Version 1.10.0 supports this project's React 18. Its Tailwind examples are for version 4; this project uses 3.
- **Not Radix as well.** It does the same job, and one such library is enough.
- **No Material, Atlassian or Geist packages.** We take ideas from them, not their look.
- **Storybook: not yet.** Settings has about ten parts, and `client/dev-preview/` already shows the real app with fake data. Add Storybook when there are around twenty parts or a second regular contributor. Version 11 works with the project's React, Vite and TypeScript. It could not show the native bar.

**Adding an option.** Answer these in order, and stop at the first "no":

1. Can the app decide this by itself? Then don't add an option.
2. Does someone need it who is not a developer of this app?
3. Which tab? Everyday or Advanced?
4. Is it clear from a title of at most five words, without an explanation below it?
5. Does it send data or cost money? Then use the two steps in section 9.
6. Does the tab still fit without scrolling?

**Adding a feature.** Describe it as a dictation: which key, what the bar shows in each state, what happens on Esc, what happens when it fails, where the text ends up. If it needs a new bar state, add that to the reference page first. If it needs a fifth tab, discuss it first; six is the most that works at all.

**Before a UI change is finished**

- Compare it with the reference page, in light and dark, and look at it in a contrast theme (in Edge: developer tools, Rendering, "forced-colors: active").
- Run `node scripts/check-ui.mjs`, `npm run i18n:check` and `npm test` in `client`. `check-ui` also fails on a color that is not on the reference page, in our style sheets, our screens and the native bar. The style sheets from SayIt may keep their old colors, but not get new ones.
- Go through section 10.
- Try the result with real content: a long microphone name, a long error, Chinese and English mixed.

**Changing this guideline.** Change the reference page first and check that no contrast value is red. Then change the rule here, in the same commit. Changes to a decision in section 1 need the owner. If the app and the guideline differ for a good reason, change the guideline.

## 12. What to change in the app

Measured in 0.4.0-alpha.5. Alpha.7 adds `Right Alt + Space` and uses Qwen for editing too, but changes nothing in the look. Each step can be released alone.

**Step 1: colors, type, shape, mark.** Done after alpha.7: green look, Palatino Linotype, tinted cards with indented labels, always dark bar in both versions, no scroll bar, one mark, no page titles, and the name Vocabulary.

**Step 2: layout and words.** Done in alpha.8: no gray notes, a message with its button wherever something does not work or needs a restart, Advanced, one name per feature, and every tab fits the default window. Two parts of step 4 came with it, because the new layout needs them: Qwen takes its two steps, and Remove is inside the editor.

**Step 3: floating bar.** Done in alpha.9, in both versions: one line at 14 px, "Edit" inside the bar, the working ring, minutes and seconds, new display times and words, captions without an empty box, and the result card with its title, reason and buttons. The bar no longer names the microphone. Alpha.9 also keeps every tab ready, so a switch never shows a default before the saved choice.

**Step 4: behavior.** Done in alpha.10: Undo for a removed term, a question before a saved key is removed (all three keys), and the first run as in section 5. For its box, holding the key and letting go now also works while the app's own window has the focus. Remove in the term editor is no longer red, because it can be undone.

**Step 5: safety net.** Done in alpha.11: Settings and both versions of the bar follow Windows contrast themes, and `check-ui` catches colors outside the list. With this, all steps are done.

## 13. Sources

Read on 2026-12-30. Where a page's rule is stated above as a number, it comes from that page.

| Source | What we took | What we left |
|---|---|---|
| [Laws of UX](https://lawsofux.com/) | [400 ms](https://lawsofux.com/doherty-threshold/), [familiar behavior](https://lawsofux.com/jakobs-law/), [fewer choices](https://lawsofux.com/hicks-law/), [the app carries the complexity](https://lawsofux.com/teslers-law/), [one emphasized thing](https://lawsofux.com/von-restorff-effect/), [forgiving input](https://lawsofux.com/postels-law/), [grouping](https://lawsofux.com/law-of-common-region/) | Artificial progress and deliberate delays. They conflict with principle 3 |
| [Material 3](https://m3.material.io/) | The overall look: tinted surfaces instead of shadows, color roles in pairs, round shapes, [hover and pressed strength](https://github.com/material-components/material-web/blob/main/tokens/versions/v0_192/_md-sys-state.scss), [times and easing](https://github.com/material-components/material-components-android/blob/master/docs/theming/Motion.md), [switches act at once](https://m3.material.io/components/switch/guidelines) | Large type, ripples, floating action buttons, bouncy motion |
| [Atlassian](https://atlassian.design/design-system) | [Naming colors by job](https://atlassian.design/foundations/color), [focus ring of 2 px with a 2 px gap](https://atlassian.design/foundations/radius), [how to write errors](https://atlassian.design/foundations/content/designing-messages/error-messages) and [empty lists](https://atlassian.design/foundations/content/designing-messages/empty-state) | Its size. It is built for many large products |
| [Apple](https://developer.apple.com/design/) | [Fewer settings](https://developer.apple.com/design/human-interface-guidelines/settings), [follow the system's light or dark mode](https://developer.apple.com/design/human-interface-guidelines/dark-mode), [no motion on frequent actions](https://developer.apple.com/design/human-interface-guidelines/motion), [ask when needed, not at launch](https://developer.apple.com/design/human-interface-guidelines/privacy), [writing](https://developer.apple.com/design/human-interface-guidelines/writing), [at most six tabs](https://developer.apple.com/design/human-interface-guidelines/tab-views) | Mac shortcuts and conventions, Liquid Glass, checkboxes for single options |
| [Vercel Geist](https://vercel.com/geist/introduction) and its [interface guidelines](https://vercel.com/design/guidelines) | When to show a spinner, clickable size, Undo, checking a field when you leave it, colors for native menus on Windows, equal-width digits | Capitals In Every Title, the black and white look |
| [Radix](https://www.radix-ui.com/) | [Every shade has a job](https://www.radix-ui.com/colors/docs/palette-composition/understanding-the-scale) | The library, in favor of Base UI |
| [Base UI](https://base-ui.com/react/overview/quick-start) | The library for complex parts, when needed | Nothing yet |
| [Storybook](https://storybook.js.org/) | Every state of a part gets shown and checked; the reference page does this by hand | The tool, for now |
| Microsoft: [type](https://learn.microsoft.com/en-us/windows/apps/design/signature-experiences/typography), [shape](https://learn.microsoft.com/en-us/windows/apps/design/signature-experiences/geometry), [color](https://learn.microsoft.com/en-us/windows/apps/design/signature-experiences/color) | Not on the owner's list, added because this is a Windows app: text sizes, smallest text, sentence case | Its typeface, in favor of Palatino Linotype, and its corners of 4 and 8 px |

Material's own pages could not be read automatically. Its numbers come from Google's published code, and the rule on switches from a search summary of that page. Geist's icon page showed other content, so the icon rules here are our own. So are the display times of the bar, the 40 characters, the 100 ms and the 8 seconds for Undo: they are starting points to test, not findings.
