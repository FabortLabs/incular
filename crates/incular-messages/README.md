# incular-messages

## Architecture and support

| Contract | Status |
| --- | --- |
| Ownership | Parser and checks for translated message patterns. |
| API class | backend; applications use translations through [`incular`](https://github.com/FabortLabs/incular/blob/master/system-design/ARCHITECTURE.md). |
| Support | Available on every target; no dependencies. |

A message pattern is the part of ICU's MessageFormat that Flutter's ARB files
use too: `{name}`, `{count, number}`, `{count, plural, one {…} other {…}}`,
`{rank, selectordinal, …}` and `{role, select, … other {…}}`.

`Parts` reads a pattern without allocating. `Signature` says which arguments a
pattern takes and whether a translation takes the same ones. The `translations!`
macro uses both when an application is compiled, and `incular-config` formats
with the same parser when it runs, so the two cannot disagree.
