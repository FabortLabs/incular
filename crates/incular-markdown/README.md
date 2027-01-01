# incular-markdown

An unstyled, selectable Markdown widget for Incular that stays cheap while text
streams in. Applications reach it as `incular::markdown`, with the feature
`markdown`.

```rust
use incular_markdown::{Markdown, MarkdownDocument};

let answer = MarkdownDocument::new();
let view = Markdown::document(&answer); // put it into the tree
answer.push("# Hello\n\nThis is *Mark");
answer.push("down*.");
# drop(view);
```

| Contract | Value |
| --- | --- |
| API class | application; items are Beta unless the crate-root contract states otherwise. |
| Support | Every system; no part of it is platform code. |
| Ownership | Markdown parsing and the unstyled, selectable widget that shows it while it streams in. |

## How a document grows

`MarkdownDocument::push` parses from the start of the last block, with
[`pulldown-cmark`](https://crates.io/crates/pulldown-cmark) as the parser. All
blocks before the last one whose first line is whole are final: no later text
can join that line to the block above it. Only a `[label]: address` line that
comes after its use reaches back, and then the document is parsed once more.

Each block is the input of a `Keep`, in groups of 16 blocks, so a piece builds
the last block and compares one pointer for each group before it. A code block is
a paragraph for every 32 lines, and a growing one shapes only its last.

`Markdown::new` keeps a document of its own. When it gets a text that begins
with the one before, it pushes the rest.

## What it reads

CommonMark with tables, strikethrough, task lists, and bare `http` and `https`
addresses. It has no footnotes, math or front matter.

Text may come from strangers. HTML is text. Images load nothing and show their
description. Only `http`, `https` and `mailto` addresses become links; the
[`url`](https://crates.io/crates/url) crate reads the scheme as a browser would,
so a line break within `javascript:` hides nothing.
