# Tokens per screen

Coding agents write most application code, and pay for each token of it. This
benchmark holds ten common screens, each written twice with the same content,
behavior and state: idiomatic Flutter in `flutter/`, idiomatic Incular in
`incular/`. One difference is left: Incular has nothing yet that gives the local
time as text, so its chat takes `now` from the caller. `crates/incular/tests/token_screens.rs` compiles and lays out every
Incular screen, so the counted code works.

| Screen | Flutter | Incular before | Incular |
| --- | ---: | ---: | ---: |
| chat | 690 | 771 | 641 |
| dashboard | 867 | 914 | 735 |
| list_details | 675 | 789 | 671 |
| media | 719 | 850 | 658 |
| onboarding | 731 | 791 | 638 |
| profile_form | 799 | 947 | 747 |
| search | 553 | 559 | 492 |
| settings | 862 | 1113 | 746 |
| sign_in | 733 | 941 | 792 |
| tabs | 801 | 834 | 615 |
| Total | 7430 | 8509 | 6735 |

"Incular before", in `incular-before/`, is the same screens as the
documentation taught them, written from it and never compiled, until
`widgets!`, `local`, the callbacks of `Signal` and the other
[short forms](../../docs/content/docs/api/extensions/short-forms.mdx) existed.

The counts are of whole files, formatted by `rustfmt` and by hand as
`dart format` would, in OpenAI's public `o200k_base` encoding. Other models
split text differently, so compare the columns rather than trust one number.
Count again with:

```text
cd /tmp && npm install js-tiktoken@1.0.21
cp -r <checkout>/benchmarks/tokens . && node tokens/count.mjs
```

## What an agent reads

| Text | Tokens |
| --- | ---: |
| `AGENTS.md` of a new app | 887 |
| `cargo incular api` | 1,826 |
| `llms.txt`, the list of pages | 5,854 |
| A documentation page, median | 542 |
| All 204 pages, as served | 117,469 |

`cargo incular api` answers what took `llms.txt` and three to six pages before.
Keep it under 2,000 tokens.

## Writing a screen

Write what someone who knows the framework writes, neither padded nor
squeezed, and keep the two versions equal in what they show and do. If the
Incular version is longer, find out why: that is the API to fix.
