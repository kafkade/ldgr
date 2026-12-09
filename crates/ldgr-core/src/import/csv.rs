//! CSV reader for bank statements.
//!
//! Follows RFC 4180 where banks do: fields separated by a delimiter, optional
//! double quotes around a field (`""` is a literal quote), and quoted fields
//! that may span lines. CRLF and LF line endings are both accepted, blank lines
//! are skipped and fields are trimmed. Every record keeps the line it starts
//! on, so errors can point at the file.

/// Delimiters a statement may use, in the order ties are broken.
pub const DELIMITERS: [char; 4] = [',', ';', '\t', '|'];

/// One CSV record and the 1-based line it starts on.
#[derive(Clone, PartialEq, Eq)]
pub struct CsvRecord {
    pub line: usize,
    pub fields: Vec<String>,
}

impl std::fmt::Debug for CsvRecord {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CsvRecord")
            .field("line", &self.line)
            .field("fields", &self.fields.len())
            .finish()
    }
}

/// Why a CSV document can't be read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CsvError {
    #[error("line {line}: a quoted field is never closed")]
    UnclosedQuote { line: usize },
}

/// The delimiter used by the first non-blank line: whichever of [`DELIMITERS`]
/// appears most often outside quotes (`,` when none does).
pub fn detect_delimiter(input: &str) -> char {
    let first = input.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    let mut counts = [0usize; DELIMITERS.len()];
    let mut quoted = false;
    for c in first.chars() {
        if c == '"' {
            quoted = !quoted;
        } else if !quoted && let Some(i) = DELIMITERS.iter().position(|d| *d == c) {
            counts[i] += 1;
        }
    }
    let mut best = 0;
    for i in 1..DELIMITERS.len() {
        if counts[i] > counts[best] {
            best = i;
        }
    }
    DELIMITERS[best]
}

/// Read every record of `input` (a leading byte-order mark is ignored).
///
/// # Errors
///
/// [`CsvError::UnclosedQuote`] when a quoted field runs to the end of the input.
pub fn read_records(input: &str, delimiter: char) -> Result<Vec<CsvRecord>, CsvError> {
    let input = input.strip_prefix('\u{FEFF}').unwrap_or(input);
    let mut records = Vec::new();
    let mut fields: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut line = 1;
    let mut record_line = 1;
    // Whether the current field started with a quote, and whether it's still open.
    let mut quoted = false;
    let mut in_quotes = false;
    let mut chars = input.chars().peekable();

    let end_field = |fields: &mut Vec<String>, field: &mut String, quoted: &mut bool| {
        let value = std::mem::take(field);
        fields.push(if *quoted {
            value
        } else {
            value.trim().to_string()
        });
        *quoted = false;
    };

    while let Some(c) = chars.next() {
        if in_quotes {
            match c {
                '"' if chars.peek() == Some(&'"') => {
                    chars.next();
                    field.push('"');
                }
                '"' => in_quotes = false,
                '\r' if chars.peek() == Some(&'\n') => {}
                '\n' => {
                    line += 1;
                    field.push('\n');
                }
                _ => field.push(c),
            }
            continue;
        }
        match c {
            '"' if field.trim().is_empty() && !quoted => {
                field.clear();
                quoted = true;
                in_quotes = true;
            }
            '\r' if chars.peek() == Some(&'\n') => {}
            '\n' => {
                end_field(&mut fields, &mut field, &mut quoted);
                push_record(&mut records, record_line, std::mem::take(&mut fields));
                line += 1;
                record_line = line;
            }
            c if c == delimiter => end_field(&mut fields, &mut field, &mut quoted),
            // Text after a closing quote is kept as written.
            _ => field.push(c),
        }
    }
    if in_quotes {
        return Err(CsvError::UnclosedQuote { line: record_line });
    }
    end_field(&mut fields, &mut field, &mut quoted);
    push_record(&mut records, record_line, fields);
    Ok(records)
}

fn push_record(records: &mut Vec<CsvRecord>, line: usize, fields: Vec<String>) {
    if fields.iter().all(String::is_empty) {
        return;
    }
    records.push(CsvRecord { line, fields });
}

/// Parse CSV text into rows of fields, detecting the delimiter when `None`.
/// Lenient: an unclosed quote yields no rows.
pub fn parse_csv(input: &str, delimiter: Option<char>) -> Vec<Vec<String>> {
    let delimiter = delimiter.unwrap_or_else(|| detect_delimiter(input));
    read_records(input, delimiter)
        .map(|records| records.into_iter().map(|r| r.fields).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields(input: &str, delimiter: char) -> Vec<Vec<String>> {
        read_records(input, delimiter)
            .unwrap()
            .into_iter()
            .map(|r| r.fields)
            .collect()
    }

    #[test]
    fn simple_rows_and_trailing_delimiter() {
        assert_eq!(
            fields("a,b,c\n1,2,3,\n", ','),
            vec![vec!["a", "b", "c"], vec!["1", "2", "3", ""]]
        );
    }

    #[test]
    fn quoted_fields_keep_delimiters_quotes_and_newlines() {
        let input = "\"hello, world\",42,\"say \"\"hi\"\"\"\r\n\"two\r\nlines\",x\r\n";
        let records = read_records(input, ',').unwrap();
        assert_eq!(records.len(), 2);
        assert_eq!(records[0].fields, vec!["hello, world", "42", "say \"hi\""]);
        assert_eq!(records[1].fields, vec!["two\nlines", "x"]);
        assert_eq!(records[1].line, 2);
    }

    #[test]
    fn line_numbers_count_blank_lines_and_multiline_fields() {
        let input = "h1,h2\n\n\"a\nb\",1\nc,2\n";
        let lines: Vec<usize> = read_records(input, ',')
            .unwrap()
            .iter()
            .map(|r| r.line)
            .collect();
        assert_eq!(lines, vec![1, 3, 5]);
    }

    #[test]
    fn an_unclosed_quote_is_an_error_with_its_line() {
        assert_eq!(
            read_records("a,b\n1,\"open\n", ','),
            Err(CsvError::UnclosedQuote { line: 2 })
        );
    }

    #[test]
    fn detects_the_most_frequent_delimiter_outside_quotes() {
        assert_eq!(detect_delimiter("a\tb\tc\n"), '\t');
        assert_eq!(detect_delimiter("Date;Text;Amount\n"), ';');
        assert_eq!(detect_delimiter("\"a;b;c\",d,e\n"), ',');
        assert_eq!(detect_delimiter("\n\na|b|c\n"), '|');
        assert_eq!(detect_delimiter("single\n"), ',');
    }

    #[test]
    fn strips_a_byte_order_mark_and_skips_blank_lines() {
        assert_eq!(parse_csv("\u{FEFF}a,b\n\n  \n1,2", None).len(), 2);
        assert_eq!(parse_csv("\u{FEFF}a,b\n", None)[0][0], "a");
    }
}
