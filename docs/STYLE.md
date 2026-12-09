# Interface style

Smaltino uses the same component names and design tokens on web, Android and iOS.
When changing a screen, start with the corresponding component in each app. For
example, a room and its last message use a two-line `ListRow`. A menu action uses
a compact row. A checkbox row exposes one labelled checkbox to a screen reader.

| Platform | List row | Spacing, corners, motion and elevation |
|---|---|---|
| Web | [ListRow.tsx](../web/src/ListRow.tsx) | [CSS tokens](../web/src/tokens.css) |
| Android | [ListRow.kt](../android/app/src/main/kotlin/net/oele/smaltino/ui/ListRow.kt) | [Kotlin tokens](../android/app/src/main/kotlin/net/oele/smaltino/ui/Tokens.kt) |
| iOS | [ListRow.swift](../ios/Smaltino/ListRow.swift) | [Swift tokens](../ios/Smaltino/Tokens.swift) |

## Text and colour

Use the theme's roles for text, surfaces, selected items and errors. The timeline
and composer have their own conversation colours. The default palette uses dark
text on white by day and light text on black by night. Other palettes supply their
own colours for the conversation. Pair each text or icon colour with its intended
background. Use the user's chosen typeface and text size. Tabular figures keep a
timestamp or count steady as its digits change.

Destructive actions use the theme's error colour on all three apps. On iOS that
includes `role: .destructive` buttons the app draws (`DangerWords`); iOS's own red
remains only in system alerts and menus. Text on iOS's glass bar buttons uses
`glassAccent` (`onGlass()`): the accent, lightened in its own hue until it reaches
4.5:1 on the lightest glass grey seen by night (`glass` in
[pairs.json](../scripts/theme/pairs.json)).

Use short sentences and the same words for the same action across the three apps.
Label buttons with the action in sentence case, such as “Set up recovery”. End
feedback such as “Link copied.” with a full stop. Use “device” when the same text
can appear on a phone or computer. Keep emoji for messages and reactions.

## Layout and interaction

- Reserve room for images and previews while they load. A typing indicator,
  reaction or read receipt should keep the message being read in place.
- Use the short motion token for a change of state, medium for content appearing
  inside a screen and long for a screen transition. Respect reduced motion and
  keep status changes readable when animation is disabled.
- Give a small icon a generous hit area. Aim for 48 CSS pixels on a coarse
  pointer, 48 dp on Android and 44 pt on iOS. Preserve keyboard focus on web,
  Material press feedback on Android, and native navigation and sheets on iOS.

Compare changes on the actual screen in light and dark themes. Run
[scripts/check-design.py](../scripts/check-design.py) for spacing, radii and iOS
roles, and [scripts/check-theme.py](../scripts/check-theme.py) for text and
control contrast and palette agreement across platforms.
