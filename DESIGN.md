# cozzle design notes

Minimal rules for looking like a macOS dark mode app. The values live in code (`src/theme.rs`, `src/motion.rs`); this file only records what they mean and where they are used. New screens use only the tokens below. If you need to write a number directly, add a token first.

## Color (`theme.rs`)

| Token | Used for |
|---|---|
| `background` · `sidebar` · `inspector` · `tab_strip` | Window layers. The center is darkest; side panels are one step lighter |
| `popover` | Layers floating above the window, such as menus and popovers. Together with the `border` border and `shadow_lg` |
| `group` | Background of settings group cards |
| `control` / `control_hover` | Secondary buttons, pop-up buttons (up/down arrows), − and + buttons |
| `control_off` | Background of a switch that is off. `accent` when on |
| `row_hover` | Row under the mouse (`motion::hover_fill`) |
| `selection` | Selected row (sidebar tab, file) |
| `segment_track` / `segment_on` | Background and selected segment of a segmented control |
| `text` / `text_secondary` / `text_muted` | Body / values and secondary text / descriptions and group titles |
| `accent` | Only for things you can press and for "on". Do not use the same blue for decoration |
| `deleted` | Failure, delete |
| `gauge(% left)` | Battery fill for the amount left. Green (`added`) when plenty, orange at 20% or less, red (`badge`) at 10% or less |

## Type

| Token | Size | Used for |
|---|---|---|
| `TEXT` | 13 | Body, row titles, menus |
| `TEXT_SMALL` | 12 | Text inside controls, tab names, dense lists |
| `TEXT_CAPTION` | 11 | Descriptions, scope labels, group titles. Never smaller than this (badge numbers at 10 are the only exception) |

Weight: regular for body, SEMIBOLD for the selected tab and group titles, MEDIUM for the selected segment. No more than three levels on one screen.

## Spacing, size, corners

- Spacing in multiples of 4 (4, 8, 12, 16). Panel padding is 10. Settings cards use the full width of the content column, and group and page titles align with the card text (13).
- `ROW_H` 32: minimum height of one settings or list row. It grows when a description is attached.
- `CONTROL_H` 22: buttons, pop-up buttons, −/+ buttons, segments. Controls in one row have the same height.
- Menu items 24, icon buttons 28 (icon 16).
- The amount left in the status bar uses the macOS menu bar battery shape `motion::battery` (body 25×12, tip 1.5×4, border 1 `text_secondary`, fill inset 1.5). Order: short name, % left, battery; details go in the tooltip.
- Corners: controls `RADIUS_CONTROL` 6, menus `RADIUS_MENU` 8, settings cards `RADIUS_GROUP` 10, switches and dots fully round.

## Control shapes

- One primary button (filled `accent`) per group. Others are secondary buttons (`control`) or text links.
- A value to choose is a pop-up button with up/down arrows (`chevrons-up-down`). Pressing it opens a menu with a check mark.
- On/off is the single `motion::switch` (32×18). Clicking anywhere on the row toggles it.
- Choosing one of two is a segmented control (`segment_on` on `segment_track`).
- Settings: label on the left, control on the right. Groups sit in rounded cards, and rows are separated by spacing, not lines.
- Settings screen: category bar on the left (icons only when narrow, names too at 440 or wider), search field at the top, collapsed "Advanced" at the end of a category. Which row is in which category lives in one table, `SECTIONS` in `settings_view.rs`.
- A one-line description goes under the name in dim text only when really needed. Longer explanations go in an ⓘ tooltip next to the name.
- Every settings control is reachable with Tab and pressed with Space or Enter. The accent border shows only for keyboard focus.

## Words for settings scope

The UI, docs and agent guide all use only two terms.

- **This Project**: `<project>/.cozzle/settings.json`. A row shows it with a blue dot + "This Project" under the name and a reset icon (tooltip "Use All-Projects Value").
- **All Projects**: `~/.config/cozzle/settings.json`. While saving to this project, a row that cannot go in the project file shows a lock next to the name (tooltip "Saved for all projects").
- A row always shows the value actually in effect. Where to save is chosen with the segmented control "All Projects | This Project" at the top of a category and the one-line description below it ("This Project" is dimmed when no project is open). The UI words live in one place, `scope_words` in `settings_view.rs`.

## Voice

- Keep UI text short. Do not put long explanations on screen; the wiki explains.
- Text left on screen is only what the user must know: errors, confirmations, things to do, settings scope. One line (about 40 Korean characters), with no extra explanation.
- Leave out a settings row description when the title already makes the meaning clear; otherwise use a short phrase. Empty states are short noun phrases, tooltips a few words.
- Text lives as keys in `locales/<language>.json` and is read with `i18n::tr`. Put new text in all 8 language files (`cargo test` checks keys and `{placeholders}`).
- For operating system concepts, use the standard macOS term in that language (설정, 전체 디스크 접근 권한, Settings, Full Disk Access and so on).

## Motion (`motion.rs`)

No playful motion. No bounce, shake or zoom; only position, opacity and color.

| Constant | Duration | Curve | Used for |
|---|---|---|---|
| `HOVER` | 90ms | Ease out | Row background filling in |
| `FADE` | 120ms | Ease out | Content changing |
| `ENTER` / `EXIT` | 140 / 110ms | Ease out / ease in | Menus and palette appearing / disappearing |
| `SWITCH` | 180ms | Ease out | Switch knob and background color |
| `MOVE` | 200ms | Ease in-out | Sidebar width, folding and unfolding, status bar battery (`battery`) fill |
| `PULSE` | 1200ms, repeating | Ease in-out | Opacity of a dot that marks something that just changed ("AI Editing") |

- Reversing midway goes back from the current position (`Fold`, `hover_fill`, `switch`).
- Nothing moves on first draw, only after a value changes.
- Switching tabs does not animate. Covering or dimming the content makes the terminal look like it flickers.
- When the system "Reduce motion" is on, draw the end state at once.
