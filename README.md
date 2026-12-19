# bddkit-crate-json

The JSON path reader and matcher behind [bddkit](https://github.com/bddkit/bddkit)'s JSON assertions. The core and the `bddkit-api` plugin both depend on this crate, so a JSON check means the same thing everywhere.

## `contains` is loose, `equals` is strict

This is deliberate, and a change to it is a breaking change.

- **`matcher::contains`** is a subset match. An object may have extra fields. An array holds every expected element somewhere, in any order, and may have extra elements (the semantics of Imbo, on purpose). Do not tighten it: strict comparison is `equals`, a separate function.
- **`matcher::equals`** is exact. The same keys, the same length, element by element in order.
- **`matcher::not_contains`** is the negative of `contains`, with the same looseness.

The tests in `src/lib.rs` and `src/matcher.rs` pin both rules.

## Matchers

A string in the expected JSON of the form `@name(args)` is a matcher, not a literal:

- `@variableType(string|int|float|bool|array|object|null)` checks the type of the value.
- `@arrayLength(N)` checks the length of an array.
- `@regExp(/pattern/)` checks a string against a regular expression.

Any other `@name(...)` is reported as an unknown matcher. A string that is not of that form, such as `@home`, is compared as is.

## Paths

`path::select(root, path)` returns the nodes a path selects, zero or more. `path::read(root, path)` returns exactly one node. `path::count(root, path)` returns how many elements the path selects. `path::validate(path)` checks the whole syntax without a document, the literals of conversion functions included.

The path is read character by character, brackets and quotes before dots. An optional `root.` prefix is accepted. A path may start with a bracket when the root is an array: `[currency=usd].id`. The path text never contains `"`, because a step parameter cannot carry one, so values are quoted with `'`.

### Brackets

| Form | Meaning |
| --- | --- |
| `a.b` | Key access |
| `['content.type']`, `['#']` | Key access for a key with a dot or another special character |
| `[2]`, `[-1]` | Index. A negative index counts from the end. After a filter it picks from the matches |
| `[<operand> <op> <value>]` | Filter |

`<op>` is one of `=`, `!=`, `<`, `<=`, `>`, `>=`, with optional spaces around it. `<operand>` is a path relative to the element (`currency`, `owner.id`, `tags[0]`, `items.#`, `items[sku=X].#`), or a conversion function around one. Anything else in brackets (`[abc]`, `[]`) is a syntax error that names its position. The text after a closing bracket must continue the path, so a bad value from a variable fails instead of reading another node.

### Values

An unquoted value runs to `]` and is trimmed. It may hold `.`, `=`, `/`, `+` and non-ASCII characters: `[version=1.2]`, `[token=ab+c/==]`.

A quoted value starts with `'` and ends at the first `'` followed, after optional spaces, by `]`. There are no escapes and a backslash means nothing: `[name='O'Neil']`, `[x='a]b']` and `[x='a"b']` work as written. `[name='<<client>>']` works for any variable value except one that contains `']`. `[x=]` is an error that suggests `''` for an empty string, since the usual cause is an empty variable.

An unquoted literal is typed: a JSON number (`42`, `-1.5`, `1e3`; `007` is a string), `true`, `false` or `null`. Everything else is a string. A quoted value is always a string.

### Comparison

`=` holds only when the types match: `[id=42]` does not match `"42"`, and `[id='42']` does not match `42`. Numbers compare as numbers (`10` equals `10.0`), exactly and without `f64`, as long as the document keeps them as JSON integers or finite floats. When nothing matches and an element holds the same text under another type, the message says so: `element 2 has id as the string "42"; write [id='42']`.

`!=` is exactly the negation of `=`, as in RFC 9535: an element without the field matches `[currency!=eur]`. `null` and a missing field differ: `[x=null]` matches only an explicit `null`.

`<`, `<=`, `>` and `>=` order a number against a number and a string against a string (by code point). An element where the field is missing or `null` does not match. A string against a number is an error that names the element, with a hint to use `decimal(…)`. Element numbers start at 0, like indexes. After a narrowing filter they count within that selection, and the message says so (`element 1 of a[x=1]`). The position in a syntax error is a 0-based character offset in the path after `root.`.

### Conversion functions

A function converts the field of each element, and the literal on the other side by the same function. There is no implicit coercion.

| Function | Accepts | Compares |
| --- | --- | --- |
| `int` | a JSON integer, or a string `-?[0-9]+` | exactly, any length |
| `float` | a number or a numeric string | as `f64` |
| `decimal` | a number or a decimal string (`100.10`, `-1.5e3`) | exactly: `"100.10"` equals `100.1` |
| `string` | any scalar, as its JSON text (`42` becomes `"42"`) | as strings |
| `bool` | `true`, `false`, `"true"`, `"false"` | as booleans |
| `datetime` | RFC 3339 and the forms `jiff::Timestamp` parses (no seconds, `+0200`, an RFC 9557 annotation) | as instants: `10:00+02:00` equals `08:00Z` |
| `date` | a date, or a date-time with or without an offset | the calendar date as written, in the value's own offset |

A field value the function cannot convert is an error that names the element, and `null` is such a value for every function except `string`, which reads it as `"null"`. Under a function a missing field does not match (except for `!=`), but a `null` field is an error, so `[price!=null][decimal(price) > 1]` skips the nulls first. `int` takes a JSON integer, so `10.0` is an error there. A literal the function cannot convert is a syntax error, reported by `validate`. `datetime` needs an offset in the value, and a date-only literal (`'2026-12-01'`) means the start of that day in UTC. The literal of `date` has no time. `int` and `decimal` keep sign, digits and exponent and compare in time linear in the text. A written exponent above 10^9 is an error, so `1e-1000000000` answers at once. `NaN`, `inf`, spaces, `,` and `0x…` are rejected.

### Selections and counts

A filter yields a selection: the matching elements, possibly none. `[a=1][b=2]` narrows it (AND). `[a=1][0]` is the first match and `[a=1][-1]` the last. An index outside the selection gives nothing. `.field` after a selection takes the field of each element, and elements without it drop out. A filter or `#` after such a selection of fields needs exactly one node: one node is used as it is, none is nothing, and several are an `Ambiguous` error. A filter applies to an array only.

`#` counts what stands right before it. After a key or an index it is the length of the array there (`accounts.#`). After a filter it is the number of matches (`accounts[currency=usd].#`), 0 for none. On something that is not an array it is an error. A key literally named `#` is written `['#']`.

Inside a condition the same rules apply to each element: `orders[items.# > 2]`, `orders[items[sku=X].# > 0]`. An element where the operand is missing does not match, except for `!=`. An operand that selects several nodes in one element is an error.

`#` produces a number, not a node, so it ends a path: `select` and `read` refuse a path that ends in `#` and point to `count`, which accepts the path with or without the trailing `#`. `path::ends_in_count(path)` tells whether a path ends that way, so a caller does not copy the rule.

### Errors of a path

`PathError::kind()` returns `Syntax`, `NotFound`, `Ambiguous` or `Type`. `read` reports zero matches as `NotFound` (`no element of accounts has currency=usd (found: eur, eur)`, at most 10 values) and several as `Ambiguous` (`2 elements of accounts match currency=eur; narrow the filter or use an index`). `select` returns an empty list for a key or an index that is not there.

Not supported: OR, `in`, regular expressions, functions other than the conversions above, and full JSONPath (`$..`, `?()`).

## Errors

The crate has its own error types and knows nothing of bddkit's failure classes: [`Mismatch`], [`UnexpectedMatch`], [`PathError`] (with its `PathErrorKind`) and [`InvalidJson`]. The caller decides what class a failure has. Messages quote values whole, as JSON text, and never cut them: a host that masks secrets can find the whole value in the text, and should shorten the message after masking. A secret that JSON escapes (`"`, `\`, control characters) is not found as written.

## Releases

release-plz publishes from `main` with `semver_check` on, and writes the CHANGELOG. A change to the matcher takes two pull requests: a release of this crate, then the bump of the dependency in bddkit. To work on both at once, point bddkit at a local checkout with a `[patch.crates-io]` entry and never commit it.

## License

Apache-2.0.
