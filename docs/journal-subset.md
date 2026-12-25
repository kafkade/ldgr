# ldgr Journal Subset Specification v1.0

ldgr supports a **strict subset** of hledger's journal format for import and
export. This document defines exactly what is supported, what is not, and how
ldgr's behavior differs from hledger.

## Supported Features

### Transactions

A transaction starts with a date line followed by one or more indented posting
lines. A blank line (or end of file) terminates the transaction.

```journal
2024-01-15 * (1001) Whole Foods  ; weekly groceries
    Expenses:Food:Groceries          42.50 USD
    Assets:Checking                 -42.50 USD
```

**Date formats**: `YYYY-MM-DD` or `YYYY/MM/DD`

**Status markers** (optional, between date and description):

- `*` — cleared
- `!` — pending
- (none) — unmarked

**Transaction code** (optional, in parentheses): `(1001)`

**Description**: free-form text after the status/code, up to a comment or end of
line.

### Postings

Each posting is an indented line (at least 2 spaces or 1 tab) containing an
account name and an optional amount.

```journal
2024-01-15 Groceries
    Expenses:Food       42.50 USD
    Assets:Checking
```

- **Account names**: colon-separated hierarchy (e.g., `Assets:Checking:Chase`)
  starting with one of the five roots — `Assets`, `Liabilities`, `Income`,
  `Expenses`, `Equity` — which sets the account's type. The root may be written
  in any capitalization (`assets:checking`); the import stores it as
  `Assets:checking` and the preview says so. Any other root is an error with
  its line number. Names follow the app's account name rules (no empty
  segments, no `;`, no two consecutive spaces).
- **Existing accounts**: a name equal to an existing account's ignoring case
  posts to that account. Posting to an archived account is an error; restore
  the account first.
- **Amount-less postings**: at most one posting per transaction may omit the
  amount. ldgr infers the balancing amount.
- **Amount separation**: at least 2 spaces between account name and amount.
- **Balance**: every transaction must balance exactly in each commodity;
  an unbalanced transaction is an error with its line number.

### Amounts

```journal
    Expenses:Food       42.50 USD    ; postfix commodity
    Expenses:Food      $42.50        ; prefix commodity (single-char symbols)
    Expenses:Food       42.50        ; no commodity (uses account default)
    Expenses:Food      -42.50 USD    ; negative
```

- **Decimal point**: `.` (period)
- **Negative amounts**: `-` prefix on quantity
- **Commodity position**: postfix (`42.50 USD`) or prefix for single-character
  symbols (`$42.50`, `€100`, `£50`)
- **Exactness**: quantities are parsed exactly. A quantity with more than 28
  decimal places, or more significant digits than can be stored exactly, is an
  error with its line number — never rounded. Exponents (`1e3`), digit
  separators (`1_000`, `1,000`) and a leading `+` are errors.
- **All or nothing**: an import that fails (or is cancelled by locking the vault)
  writes nothing, so it can be retried.

### Balance Assertions

A posting may include a balance assertion after the amount, introduced by `=`:

```journal
    Assets:Checking    -42.50 USD = 1457.50 USD
```

The assertion states the expected account balance *after* this posting. Only
single-commodity assertions are supported. With an inferred amount, put two
spaces between the account name and `=` (`Assets:Checking  = 1457.50 USD`).
This checks the balance; it does not assign the balance or infer a second
posting's amount.

Assertions are checked before anything is written, against the account alone
(not its sub-accounts) in the asserted commodity: the vault's postings dated on
or before the transaction's date, then the journal's transactions in date
order (file order within a day), each posting counted before its own assertion.
A failed assertion stops the import; the preview shows the line, the expected
balance and the balance the account would have.

### Comments and Tags

```journal
; file-level comment
# also a comment

2024-01-15 Description  ; transaction comment, tag:value
    Account    42.50 USD  ; posting comment, project:alpha
```

- **Line comments**: lines starting with `;` or `#` (at any indentation level)
- **Inline comments**: `;` after the description or amount
- **Tags**: `key:value` pairs inside comments. The key is everything before the
  first colon; the value is everything after (trimmed). Multiple tags are
  separated by commas.
- **Transaction note and tags on import**: a transaction comment becomes a
  note plus structured tags when that loses nothing: every tag name is letters,
  digits, `_` and `-` (at most 64 characters, values at most 256, at most 32
  tags, no repeated name), the remaining text is a valid note (at most 1,000
  characters, no `;` or line breaks, no part that reads as a tag), and no
  comma-separated part is empty. Tag order and the spacing around commas and
  colons are normalized. Any other comment is kept exactly as written, as the
  note, with no tags. Posting comments and separate indented comment lines
  are not imported.

### Account Declarations

```journal
account Assets:Checking
account Expenses:Food:Groceries
```

Declares an account name: the import creates it even if no transaction uses
it. The root sets the account type; `type:` tags and indented sub-directives
under `account` are errors. Separate an inline comment with at least two
spaces before `;`, as in hledger.

### Commodity Declarations

```journal
commodity USD
commodity 1,000.000 BTC
```

Defines a commodity. Its display precision comes from the sample amount if
there is one (`1,000.000 BTC` → 3 decimals), else the most decimals the
journal uses for that symbol, else 2. A commodity already defined in the vault
keeps its definition. Indented sub-directives (`format`, `note`) are an error.

### Price Directives

```journal
P 2024-01-15 AAPL 185.50 USD
P 2024-01-15 EUR 1.08 USD
```

Records a market price: on `DATE`, one unit of `COMMODITY` is worth `AMOUNT`.
A price the vault already has for the same pair and date is skipped; a
different value for that pair and date is an error.

### Preview and import

The app previews an import before writing anything: the transactions, new
accounts (and existing accounts the journal spells differently), commodities,
prices, the date range and the number of balance assertions checked — or every
problem, by line. Problem messages never repeat the file's amounts, names or
text. Transactions that match ones already in the vault (same date,
description and postings) are counted as a warning; importing them anyway adds
them again.

The import is all or nothing, in one write. It goes ahead only if the file and
the ledger are unchanged since the preview and the vault hasn't been locked in
between; otherwise the app previews again.

## Unsupported Features

The following hledger features are **not supported**. Attempting to import a
journal containing these features produces a clear error with the line number.

| Feature | Syntax | Workaround |
| --- | --- | --- |
| Include directives | `include other.journal` | Flatten with `hledger print -f main.journal > combined.journal` |
| Automated transactions | `= expr` | Create transactions manually |
| Periodic transactions | `~ monthly` | Use ldgr's budgeting module instead |
| Multi-commodity balance assertions | `= 100 USD, 0.5 BTC` | Use single-commodity assertions |
| Lot/cost notation | `10 AAPL {185.50 USD}` | Use ldgr's native lot tracking |
| Unit and total cost notation | `10 AAPL @ 185.50 USD`, `@@ 1855 USD` | Post the converted amount and record a `P` price |
| Sub-account-inclusive or exact assertions | `=*`, `==` | Use `=` |
| Secondary dates | `2024-01-15=2024-01-17` | Remove the second date |
| Posting dates | `; date:2024-01-17`, `; [2024-01-17]` | Split into separate transactions |
| Posting status | `* Assets:Checking` (on an indented posting line) | Mark the transaction instead |
| Virtual postings | `(Assets:Budget)`, `[Assets:Budget]` | Use real postings |
| Directive sub-lines | indented lines under `account` or `commodity` | Remove them |
| Valuation expressions | `V`, `--value` | Use ldgr's market data module |
| Inline math | `($10 + $20)` | Pre-compute amounts |
| Timedot format | `.journal.timedot` | Convert to standard journal format |
| Payee directive | `payee Name` | Not needed for ldgr import |
| Tag directive | `tag name` | Not needed for ldgr import |
| Apply account | `apply account Assets` | Use full account names |
| Aliases | `alias old = new` | Rename accounts after import |
| Default commodity | `D $1000.00` | Specify commodities explicitly |

## Differences from hledger

| Behavior | hledger | ldgr |
| --- | --- | --- |
| Canonical store | `.journal` text files | Encrypted vault (SQLite) |
| Round-trip fidelity | Full (text files are source of truth) | Lossy (formatting, comments, whitespace not preserved) |
| Include structure | Preserved | Flattened on import |
| Auto-balance | Tolerant of floating-point rounding | Exact `Decimal` arithmetic; no tolerance |
| Date separators | `-` or `/` accepted | Same |
| Multiple amount-less postings | Allowed with virtual postings | Error: at most one per transaction |
| Account roots | Any top-level name | One of the five roots, any capitalization; normalized on import |
| Account names | Case-sensitive | Case-insensitive: `assets:cash` is `Assets:Cash` |

## Grammar (Informal BNF)

```text
journal     = { line }
line        = blank | comment | directive | txn_header
blank       = NEWLINE
comment     = [ INDENT ] (";" | "#") TEXT NEWLINE

directive   = account_decl | commodity_decl | price_dir | unsupported_dir
account_decl   = "account" SPACE account_name [ SEP ";" TEXT ] NEWLINE
commodity_decl = "commodity" SPACE ( symbol | amount ) NEWLINE
price_dir      = "P" SPACE date SPACE symbol SPACE amount NEWLINE
unsupported_dir = ("include" | "=" | "~" | "payee" | "tag" | ...) TEXT NEWLINE → ERROR

txn_header  = date [ SPACE status ] [ SPACE code ] SPACE description
              [ SPACE ";" txn_comment ] NEWLINE
              posting { posting }
posting     = INDENT account_name [ SEP amount ] [ SPACE "=" SPACE amount ]
              [ SPACE ";" posting_comment ] NEWLINE

date        = YYYY ("-" | "/") MM ("-" | "/") DD
status      = "*" | "!"
code        = "(" TEXT ")"
description = TEXT  (up to ";" or NEWLINE)
account_name = WORD { ":" WORD }     (letters, digits, spaces, hyphens, underscores)
amount      = [ "-" ] quantity [ SPACE ] commodity
            | commodity quantity
quantity    = DIGIT { DIGIT } [ "." DIGIT { DIGIT } ]
commodity   = symbol
symbol      = LETTER { LETTER | DIGIT }   (e.g., USD, EUR, BTC, AAPL)
            | "$" | "€" | "£" | "¥"       (single-char prefix symbols)

SEP         = SPACE SPACE { SPACE }        (2+ spaces between account and amount)
INDENT      = SPACE SPACE { SPACE } | TAB  (2+ spaces or tab)
```

## Migration Guide

### Importing from hledger

In the app: **Transactions → Import → hledger Journal…** (on the Mac, also
**File → Import hledger Journal…**, ⇧⌘I). Pick the file, read the preview, then
import.

With the CLI (development builds):

```sh
# Validate before import
ldgr validate my-ledger.journal

# If the journal uses unsupported features, flatten first:
hledger print -f my-ledger.journal > flat.journal
ldgr validate flat.journal

# Import
ldgr import flat.journal
```

### Exporting to hledger

In the iPhone and Mac app, **Settings › Export…** (on the Mac also **File ›
Export…**, ⇧⌘E) writes an hledger journal or a CSV after a warning that the
file isn't encrypted ([spec 002](../specs/002-export/spec.md),
[ADR-015](adr/015-plaintext-export.md)). Export is one-way: the vault stays
the source of truth, and changes to the file don't flow back.

The whole-ledger journal holds `commodity` directives with each commodity's
display precision (`commodity 1.00 USD`, `commodity 1. JPY`), an `account`
directive for every account (archived ones marked `; archived in ldgr`), every
`P` price, and every transaction in date order with its status, bank code,
description, note and tags, postings in their stored order, exact amounts
(never rounded), omitted amounts left out, and balance assertions. It stays
within this subset: ldgr imports it back into an empty vault unchanged, and
hledger 1.52 reads it with the same balances.

A file is produced only when everything can be written exactly. A description
or note with `;` or a line break, one that starts with `*`, `!` or `(…)`, a
bank code with `)`, an amount that can't be read, a transaction that doesn't
balance, account names that differ only by case, or two prices for one pair
on one day stops the export, and the app lists what to fix.

A balance assertion that no longer holds (an earlier transaction was edited
after the import that checked it) is written as a comment, `; ldgr: balance
assertion no longer holds (= 95 USD)`, and shown as a notice.

Choosing dates and accounts writes a partial journal that is still correct in
hledger: an `Opening balances (ldgr export)` transaction on the first day sets
each selected account's starting balance against `Equity:Opening Balances`
(or `Equity:Opening Balances (export)` when that account is selected), the
range's transactions that touch a selected account follow whole, and a
`Closing balances (ldgr export)` transaction on the last day asserts each
selected account's closing balance with zero amounts. Prices are those in the
range plus the latest earlier one for each pair. Assertions on accounts
outside the selection are written as comments.

Not preserved: archived flags (marked in a comment), commodity names, price
sources, payee rules, CSV import profiles, sync state, ids, version history,
and assertions written as comments. Importing a partial journal adds its
opening and closing transactions as ordinary transactions.

The dormant CLI's `ldgr export --format hledger` predates this and doesn't
write declarations or prices.
