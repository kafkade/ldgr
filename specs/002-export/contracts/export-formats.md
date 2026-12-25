# Contract: exported file formats

The bytes `export_ledger` returns. Both formats are UTF-8. Amounts are the stored exact decimal
text (`-?DIGITS(.DIGITS)?`, `accounting::quantity`), never rounded to display precision, grouped or
given a currency sign. Examples use fixture data only.

## hledger journal — whole ledger

```journal
; Exported from ldgr 0.4.0 on 2026-12-22. Whole ledger.
; This file is not encrypted. The vault remains the authority; changes here don't flow back.
; Not preserved: archived flags (marked below), commodity names, payee rules,
; CSV import profiles, sync state, ids and version history.

commodity 1.00 EUR
commodity 1.00 USD

account Assets:Bank:Checking
account Assets:Bank:Euro
account Assets:Old Savings  ; archived in ldgr
account Equity:Opening Balances
account Expenses:Food
account Expenses:Housing

P 2026-12-01 EUR 1.08 USD

2026-11-01 Opening balances
    Assets:Bank:Checking                    5000.00 USD
    Equity:Opening Balances

2026-12-03 * (FITID-20261203-1) RENT PAYMENT  ; December
    Expenses:Housing                        1950.00 USD
    Assets:Bank:Checking

2026-12-07 Whole Foods Market  ; trip:lisbon
    Expenses:Food                             62.18 USD
    Assets:Bank:Checking                     -62.18 USD = 2987.82 USD
```

Rules ([research R7](../research.md#r7-journal-formatting)):

1. Header comment lines, then `commodity`, `account` and `P` directives, then transactions in
   (date, id) order, one blank line between blocks.
2. `commodity 1.<precision zeros> SYMBOL` (`commodity 1. JPY` for none: hledger needs the
   decimal point), or `commodity SYMBOL` without a defined precision; no
   directive for amounts without a commodity.
3. Every non-deleted account, archived ones with the inline comment `; archived in ldgr` (after two spaces); soft-deleted accounts
   still referenced by a posting are declared too.
4. Transaction line: date, then `*` or `!` for cleared or pending, `(CODE)` when stored, the
   description, and two spaces, `;` and `compose_comment(note, tags)` when there is a note or
   tags; single spaces between the parts.
5. Postings: four spaces, the account, at least two spaces, `QUANTITY SYMBOL` (a bare quantity
   for the empty commodity); an omitted amount stays omitted; a space and `= QUANTITY SYMBOL` for
   a stored assertion that holds.
6. A stored assertion that no longer holds is written as the posting comment
   `; ldgr: balance assertion no longer holds (= QUANTITY SYMBOL)` (after two spaces) and counted as a `stale-assertion` notice.

## hledger journal — selection

```journal
; Exported from ldgr 0.4.0 on 2026-12-22.
; Selection: 2026-12-01 to 2026-12-31; accounts: Assets:Bank:Checking (with subaccounts).
; Opening balances on the first day and closing checks on the last day cover the selected
; accounts only; other accounts show only the postings of the transactions included.
; This file is not encrypted. …(not-preserved list as above)

commodity 1.00 USD

account Assets:Bank:Checking
account Equity:Opening Balances
account Expenses:Food
account Expenses:Housing

2026-12-01 Opening balances (ldgr export)
    Assets:Bank:Checking                    5000.00 USD
    Equity:Opening Balances                -5000.00 USD

2026-12-03 * (FITID-20261203-1) RENT PAYMENT  ; December
    Expenses:Housing                        1950.00 USD
    Assets:Bank:Checking

2026-12-07 Whole Foods Market  ; trip:lisbon
    Expenses:Food                             62.18 USD
    Assets:Bank:Checking                     -62.18 USD = 2987.82 USD

2026-12-31 Closing balances (ldgr export)
    Assets:Bank:Checking                         0 USD = 2987.82 USD
```

Additional rules ([research R4](../research.md#r4-the-shape-of-a-selected-partial-journal)):

- **Rule 7**: Declarations cover only the commodities and accounts the file uses.
- **Rule 8**: Prices dated within the range, plus the latest earlier price per (commodity, currency).
- **Rule 9**: The opening transaction is first, on the first day; one posting per selected account and
   commodity with a non-zero starting balance, then one counterpart posting per commodity with
   the negated sum. Omitted when every starting balance is zero.
- **Rule 10**: The counterpart is `Equity:Opening Balances`, or `Equity:Opening Balances (export)`
  (then with 2, 3… appended after a space) when that name is in the selected scope.
- **Rule 11**: Included: transactions dated within the range with a posting to a selected account, whole.
- **Rule 12**: The closing check is last, on the last day: `0 SYMBOL = CLOSING SYMBOL` per selected
  account and commodity that had a balance or activity. With a single line, the same account is
  repeated with `0 SYMBOL`, because ldgr's import needs two postings.
- **Rule 13**: Stored assertions on postings of accounts outside the selection are written as
  comments and counted as `assertion-outside-selection`.

Guarantees (tested, SC-001, SC-002, SC-009): ldgr's journal import reads every file with no
issues; `hledger check assertions` passes; for the whole ledger, `hledger balance` equals ldgr's
balance sheet per account and commodity; for a selection, it equals the closing figures for
every selected account.

## CSV

```csv
type,transaction_id,date,status,code,description,note,tags,account,amount,commodity,inferred
opening,,2026-12-01,,,,,,Assets:Bank:Checking,5000.00,USD,
posting,0193b0c4-…-a1,2026-12-03,cleared,FITID-20261203-1,RENT PAYMENT,December,,Expenses:Housing,1950.00,USD,
posting,0193b0c4-…-a1,2026-12-03,cleared,FITID-20261203-1,RENT PAYMENT,December,,Assets:Bank:Checking,-1950.00,USD,true
posting,0193b0c5-…-07,2026-12-07,unmarked,,"'=HYPERLINK(""x"")",,trip:lisbon,Expenses:Food,62.18,USD,
closing,,2026-12-31,,,,,,Assets:Bank:Checking,2987.82,USD,
```

Rules ([research R6](../research.md#r6-csv-layout)):

1. Byte-order mark, header row, CRLF line ends, RFC 4180 quoting (quote a field containing `,`,
   `"`, CR or LF, or with a leading or trailing space; double inner quotes).
2. One `posting` row per posting, in (date, transaction id, posting order) order; the inferred
   amount is filled in and `inferred` is `true`.
3. A selection adds `opening` rows (first day) and `closing` rows (last day) per selected account
   and commodity, around the posting rows; those rows fill only `type`, `date`, `account`,
   `amount` and `commodity`.
4. Formula guard (FR-022): in `code`, `description`, `note`, `tags` and `account`, a value
   starting with `=`, `+`, `-`, `@`, tab or CR gets a leading `'` (then quoted if rule 1 says
   so). `amount`, `date` and the other columns are never changed.
5. The CSV isn't meant to be re-imported; it has no declarations or prices.
