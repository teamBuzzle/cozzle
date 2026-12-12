# Status dot rules

A colored dot that shows a state reads as generic, template-made UI. Avoid it by default, and use one only where it is really needed.

## 1. No status dots by default

Do not show a state as a colored dot. This covers:

- green, blue, yellow or red round dots,
- dots on the corner of an icon or avatar,
- `•` or `●` in front of text as a state mark.

## 2. Decide whether the state needs showing

1. Ask whether the user needs to know the state. If not, show nothing.
   - Example: while a live connection is fine, show nothing. Show text in place only while it is lost or reconnecting.
2. If the user needs to know, show it through the icon itself, the way a large social app would:
   - In progress: the icon turns into a progress indicator (static when reduced motion is on).
   - Done or failed: the icon turns into a check or an error icon.
   - Details: in the tooltip.

## 3. When a dot is allowed

Only when **all** of these hold:

1. The user must judge or act on the state right away, for example an unread item, or a failure or warning that needs action.
2. Text or an icon would make the screen noisier.
3. Color is not the only carrier: a tooltip, accessible label or text goes with it.

## 4. Shapes not to use even then

- An "everything is fine" mark that is always on.
- A "green dot + small gray text" next to a title.
- Dots scattered over several places on one screen.

## 5. When you keep a dot

- Put a comment next to the code that draws it, citing this rule and which of the three conditions in section 3 hold.
- List bullets, chart legend colors and color swatches are not status dots; this rule does not apply to them.
