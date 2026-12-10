# UI end-to-end tests

Playwright drives the UI (the vite dev server) in WebKit, the engine of every iPhone browser, and in Chromium,
the engine of WebView2 and Android. Each test runs at five sizes: 375×812 and 393×852 (phones held upright),
748×393 and 852×393 (phones held sideways), and 1280×800 (a desktop window). Phone sizes open the page as a
viewer, the way a phone opens it from the PC.

The data is made up (names are not real). `e2e/fixtures/<id>.json` is what the app answers for a saved fight: its view every 2 s of the
fight, its per-skill timeline and the hits of its leading players. `src/dev/fixture.ts` serves these files as
the backend (`/?fixture=102,123`, `&live=106&speed=6` plays a fight live). The fights are:

| id       | what                                              |
| -------- | ------------------------------------------------- |
| 102, 106 | field boss, 38 to 39 players                      |
| 3        | dungeon party, a long fight                       |
| 123      | dungeon party, with status effects (the hits tab) |
| 86       | 16 players                                        |
| 88       | 8 players                                         |

The hit-kind counts (強擊, 連擊, 追擊; per player and per skill) are filled in from the tags of each fight's own hit log by
`node tools/e2e-fixture-counts.mjs`. Only a player whose hits are in the log has counts (the leading players of a big
fight); 3, 123 and 200 have one player each, so their rates are the real ones (fight 3: 58.7 % / 57.4 % / 12.3 %).

```sh
npm run e2e                                   # all of them
npx playwright test e2e/meter.spec.ts --project=webkit-375
npx playwright test --grep @smoke             # what every pull request runs
npm run e2e:affected                          # the specs your branch can affect
```

## What each pull request runs

`tools/affected-e2e.mjs` builds the app with Vite and reads the real module graph. A spec runs when a changed
file is among the modules its pages are built from. `SPECS` in that file names each spec's pages (a spec missing
from it fails the run), and the app's
frame (`main.ts` and its static imports) counts for every spec. Config, fixtures, styles and the test helpers
run every spec. Playwright's own `--only-changed` can't do this: it follows only what a test file imports, not
the app code its page loads.

The smoke test (`@smoke`) runs on every pull request. Unit tests (`vitest`) always run in full because they take
about a second. The app's Rust tests run on Windows when `src-tauri/`, `proto/`, `meter/`, `ext/` or `src/types.ts`
changes; `proto/`, `meter/` and `ext/` are also tested on their own (Linux) when they change. `ci-ok`
is the one required check.

## The layout rules, and where they are checked

| Rule                                                                                                                                                                                                                                                                                        | Test                                                               |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------ |
| Ranking, list, skill rows are 25 px                                                                                                                                                                                                                                                         | `meter.spec` ranking and skills, `analysis.spec` list              |
| Number columns are as wide as their widest text: never cut, never wrapped, at most 3 px spare; cells have 8 px of padding                                                                                                                                                                   | same                                                               |
| A name stays on one line and is cut (with …, whole in its tooltip) only when its row has no room left                                                                                                                                                                                       | same: a cut name must leave ≤ 1 px before the damage               |
| A skill name is cut only at its cap, or when the damage bar beside it has under 4 px to give                                                                                                                                                                                                | `meter.spec`, `analysis.spec` skills tab (the iPhone 「狂…」 case) |
| An icon (picture, or the empty box standing in for one) beside text that can be cut keeps its width as `min-width`. Safari leaves such a picture out of a table column's width and cuts the text by as much; Playwright's WebKit does not reproduce that, so the rule is checked as written | `sweep()` `icons`, in `meter.spec` and `analysis.spec`             |
| Numbers hold in other fonts and fractional widths                                                                                                                                                                                                                                           | `meter.spec` fonts                                                 |
| Number cards: one row where they fit; an upright phone gets two rows of three; nothing cut                                                                                                                                                                                                  | `meter.spec` cards, `analysis.spec`                                |
| Replay bar is one row at every size and speed                                                                                                                                                                                                                                               | `meter.spec` replay bar                                            |
| The 「前 N 秒」 list has one line a row, and only a target is cut                                                                                                                                                                                                                           | `analysis.spec` hits tab                                           |
| Tabs are one row; the page is never wider than the window; the title name is whole                                                                                                                                                                                                          | `analysis.spec`                                                    |
| While a fight grows, a number is never painted wider than its cell, even for one frame                                                                                                                                                                                                      | `live.spec`                                                        |
| Every state: no text cut without a tooltip, nothing wrapped, nothing past the window                                                                                                                                                                                                        | every spec (`sweep`)                                               |
| The chart's vertical scale fits the part in view, not a spike outside it                                                                                                                                                                                                                    | `src/lib/__tests__/series.test.ts`                                 |
| No page error or console.error                                                                                                                                                                                                                                                              | every test                                                         |
| Saving the settings stays on the page and tab, and says 已儲存 until the form changes                                                                                                                                                                                                       | `settings.spec`                                                    |

What still needs a person: how it looks and reads (colors, spacing that feels off), and the iPhone's own fonts.
No machine here has them. WebKit with other fonts covers the widths, but not those exact glyphs.
