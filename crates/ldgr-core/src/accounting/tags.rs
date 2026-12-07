//! Transaction notes and tags (release-alpha R-05).
//!
//! A transaction has a free-text note and structured tags, `key: value` pairs
//! with unique keys kept in key order. hledger keeps both in one comment
//! (`; weekly shop, trip:paris, reimbursable:`), where any comma-separated
//! part shaped `word:…` is a tag. [`compose_comment`] writes that comment and
//! [`split_comment`] reads it back; the validation rules here make sure a
//! composed comment parses back to the same note and tags, so nothing typed as
//! a note turns into a tag on export.
//!
//! Errors never include the note or tag text.

/// The most tags one transaction may have.
pub const MAX_TAGS: usize = 32;
/// The longest tag key, in characters.
pub const MAX_KEY_CHARS: usize = 64;
/// The longest tag value, in characters.
pub const MAX_VALUE_CHARS: usize = 256;
/// The longest note, in characters.
pub const MAX_NOTE_CHARS: usize = 1000;

/// One tag. `value` may be empty (`reimbursable:`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Tag {
    pub key: String,
    pub value: String,
}

/// Why a note or tags can't be stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum TagError {
    #[error("a tag name can only use letters, digits, '_' and '-', and can't be empty")]
    InvalidKey,
    #[error("a tag name can be at most 64 characters")]
    KeyTooLong,
    #[error("a tag value can be at most 256 characters")]
    ValueTooLong,
    #[error("a tag value can't contain ',' ';' or line breaks")]
    InvalidValue,
    #[error("two tags have the same name")]
    DuplicateKey,
    #[error("a transaction can have at most 32 tags")]
    TooManyTags,
    #[error("a note can be at most 1000 characters")]
    NoteTooLong,
    #[error("a note can't contain line breaks or control characters")]
    InvalidNote,
    #[error(
        "part of the note reads as a tag (a word followed by ':'); add it as a tag, or rewrite it without the colon"
    )]
    NoteLooksLikeTag,
    #[error(
        "next to tags, a note can't have an empty part between commas or spaces before a comma"
    )]
    NoteNotSeparable,
}

/// Whether `key` is a tag name: letters, digits, `_` and `-` (hledger's tag
/// names as the journal parser reads them).
pub fn is_tag_key(key: &str) -> bool {
    !key.is_empty()
        && key
            .chars()
            .all(|c| c.is_alphanumeric() || c == '_' || c == '-')
}

/// One comma-separated part of a comment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Segment<'a> {
    Text(&'a str),
    Tag { key: &'a str, value: &'a str },
}

/// A comment's comma-separated parts, trimmed, in order: tags where a part is
/// `key:value` with a valid key (the journal parser's rule), text otherwise.
pub fn segments(comment: &str) -> Vec<Segment<'_>> {
    comment
        .split(',')
        .map(|part| {
            let part = part.trim();
            match part.split_once(':') {
                Some((key, value)) if is_tag_key(key.trim()) => Segment::Tag {
                    key: key.trim(),
                    value: value.trim(),
                },
                _ => Segment::Text(part),
            }
        })
        .collect()
}

fn is_control(c: char) -> bool {
    c.is_control() || c == '\u{2028}' || c == '\u{2029}'
}

/// Trim, check and sort tags by key.
///
/// # Errors
///
/// A [`TagError`] for an invalid or too-long key or value, a repeated key, or
/// too many tags.
pub fn normalize_tags(tags: Vec<Tag>) -> Result<Vec<Tag>, TagError> {
    if tags.len() > MAX_TAGS {
        return Err(TagError::TooManyTags);
    }
    let mut tags: Vec<Tag> = tags
        .into_iter()
        .map(|t| Tag {
            key: t.key.trim().to_string(),
            value: t.value.trim().to_string(),
        })
        .collect();
    for t in &tags {
        if !is_tag_key(&t.key) {
            return Err(TagError::InvalidKey);
        }
        if t.key.chars().count() > MAX_KEY_CHARS {
            return Err(TagError::KeyTooLong);
        }
        if t.value.chars().count() > MAX_VALUE_CHARS {
            return Err(TagError::ValueTooLong);
        }
        if t.value
            .chars()
            .any(|c| c == ',' || c == ';' || is_control(c))
        {
            return Err(TagError::InvalidValue);
        }
    }
    tags.sort();
    if tags.windows(2).any(|w| w[0].key == w[1].key) {
        return Err(TagError::DuplicateKey);
    }
    Ok(tags)
}

/// Trim a note; an empty one is no note.
///
/// # Errors
///
/// A [`TagError`] when the note is too long, has line breaks or control
/// characters, or has a part that would read back as a tag.
pub fn normalize_note(note: Option<&str>) -> Result<Option<String>, TagError> {
    let Some(note) = note.map(str::trim).filter(|n| !n.is_empty()) else {
        return Ok(None);
    };
    if note.chars().count() > MAX_NOTE_CHARS {
        return Err(TagError::NoteTooLong);
    }
    if note.chars().any(is_control) || note.contains(';') {
        return Err(TagError::InvalidNote);
    }
    if segments(note)
        .iter()
        .any(|s| matches!(s, Segment::Tag { .. }))
    {
        return Err(TagError::NoteLooksLikeTag);
    }
    Ok(Some(note.to_string()))
}

/// Check that a normalized note and tags read back unchanged from the
/// comment [`compose_comment`] writes for them, so export and re-import keep
/// them apart. A note alone always does: a comment that doesn't split is kept
/// whole as the note.
///
/// # Errors
///
/// [`TagError::NoteNotSeparable`] when the note, next to tags, wouldn't read
/// back as the same note.
pub fn check_separable(note: Option<&str>, tags: &[Tag]) -> Result<(), TagError> {
    if tags.is_empty() {
        return Ok(());
    }
    let composed = compose_comment(note, tags);
    let read_back = composed.as_deref().and_then(split_comment);
    if read_back == Some((note.map(str::to_string), tags.to_vec())) {
        Ok(())
    } else {
        Err(TagError::NoteNotSeparable)
    }
}

/// The hledger comment for a note and tags: the note, then each tag as
/// `key:value`, comma-separated. `None` when both are empty. Expects a
/// normalized note and tags.
pub fn compose_comment(note: Option<&str>, tags: &[Tag]) -> Option<String> {
    let parts: Vec<String> = note
        .filter(|n| !n.is_empty())
        .map(str::to_string)
        .into_iter()
        .chain(tags.iter().map(|t| format!("{}:{}", t.key, t.value)))
        .collect();
    (!parts.is_empty()).then(|| parts.join(", "))
}

/// Read a comment as a note and tags, if that loses nothing: every tag must
/// pass [`normalize_tags`] with no repeated key, the note (the text parts in
/// order) must pass [`normalize_note`], and no part may be empty. Tag order
/// and spacing around commas and colons are normalized. `None` means the
/// comment should be kept as it is, as the note, with no tags.
pub fn split_comment(comment: &str) -> Option<(Option<String>, Vec<Tag>)> {
    let mut text = Vec::new();
    let mut tags = Vec::new();
    for segment in segments(comment) {
        match segment {
            Segment::Text("") => return None,
            Segment::Text(t) => text.push(t),
            Segment::Tag { key, value } => tags.push(Tag {
                key: key.to_string(),
                value: value.to_string(),
            }),
        }
    }
    let note = text.join(", ");
    let note = normalize_note(Some(&note)).ok()?;
    let tags = normalize_tags(tags).ok()?;
    Some((note, tags))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tag(key: &str, value: &str) -> Tag {
        Tag {
            key: key.into(),
            value: value.into(),
        }
    }

    #[test]
    fn composes_and_splits_back() {
        let tags = normalize_tags(vec![tag("trip", " paris "), tag("reimbursable", "")]).unwrap();
        assert_eq!(tags, vec![tag("reimbursable", ""), tag("trip", "paris")]);
        let comment = compose_comment(Some("weekly shop"), &tags).unwrap();
        assert_eq!(comment, "weekly shop, reimbursable:, trip:paris");
        assert_eq!(
            split_comment(&comment),
            Some((Some("weekly shop".into()), tags))
        );
        assert_eq!(compose_comment(None, &[]), None);
        assert_eq!(
            compose_comment(Some("milk, eggs"), &[]).unwrap(),
            "milk, eggs"
        );
        assert_eq!(
            split_comment("milk, eggs"),
            Some((Some("milk, eggs".into()), vec![]))
        );
    }

    #[test]
    fn a_note_next_to_tags_must_read_back_unchanged() {
        let tags = vec![tag("trip", "paris")];
        for note in ["Lunch,, coffee", "Lunch ,coffee", "Lunch,"] {
            let note = normalize_note(Some(note)).unwrap();
            assert_eq!(
                check_separable(note.as_deref(), &tags),
                Err(TagError::NoteNotSeparable),
                "{note:?}"
            );
            // Alone, it's kept whole.
            assert_eq!(check_separable(note.as_deref(), &[]), Ok(()));
        }
        for note in [None, Some("Lunch, coffee"), Some("meet at 10:30")] {
            assert_eq!(check_separable(note, &tags), Ok(()), "{note:?}");
        }
    }

    #[test]
    fn splitting_normalizes_spacing_and_order() {
        assert_eq!(
            split_comment(" trip: paris ,weekly shop , ünïcode_tag-1:x "),
            Some((
                Some("weekly shop".into()),
                vec![tag("trip", "paris"), tag("ünïcode_tag-1", "x")]
            ))
        );
        // A colon inside text isn't a tag when what's before it isn't a name.
        assert_eq!(
            split_comment("meet at 10:30"),
            Some((Some("meet at 10:30".into()), vec![]))
        );
    }

    #[test]
    fn lossy_comments_are_kept_whole() {
        for comment in [
            "a:1, a:2",          // repeated key: the parser keeps the last
            "shop,, eggs",       // an empty part
            "key:has;semicolon", // a value the tags can't hold
            &format!("k:{}", "v".repeat(257)),
        ] {
            assert_eq!(split_comment(comment), None, "{comment}");
        }
    }

    #[test]
    fn tags_are_validated() {
        for (tags, error) in [
            (vec![tag("", "x")], TagError::InvalidKey),
            (vec![tag("two words", "x")], TagError::InvalidKey),
            (vec![tag(&"k".repeat(65), "")], TagError::KeyTooLong),
            (vec![tag("k", &"v".repeat(257))], TagError::ValueTooLong),
            (vec![tag("k", "a,b")], TagError::InvalidValue),
            (vec![tag("k", "a;b")], TagError::InvalidValue),
            (vec![tag("k", "a\nb")], TagError::InvalidValue),
            (vec![tag("k", "1"), tag(" k", "2")], TagError::DuplicateKey),
        ] {
            assert_eq!(normalize_tags(tags), Err(error));
        }
        let many = (0..33).map(|i| tag(&format!("t{i}"), "")).collect();
        assert_eq!(normalize_tags(many), Err(TagError::TooManyTags));
    }

    #[test]
    fn notes_are_validated() {
        assert_eq!(normalize_note(Some("  ")), Ok(None));
        assert_eq!(normalize_note(None), Ok(None));
        assert_eq!(
            normalize_note(Some(" paid, thanks ")),
            Ok(Some("paid, thanks".into()))
        );
        assert_eq!(
            normalize_note(Some("paid, ref: 42")),
            Err(TagError::NoteLooksLikeTag)
        );
        assert_eq!(
            normalize_note(Some("todo:")),
            Err(TagError::NoteLooksLikeTag)
        );
        assert_eq!(normalize_note(Some("a\nb")), Err(TagError::InvalidNote));
        assert_eq!(normalize_note(Some("a; b")), Err(TagError::InvalidNote));
        assert_eq!(
            normalize_note(Some(&"n".repeat(1001))),
            Err(TagError::NoteTooLong)
        );
    }

    #[test]
    fn errors_do_not_echo_text() {
        let message = normalize_note(Some("secret, ref: 42"))
            .unwrap_err()
            .to_string();
        assert!(!message.contains("secret") && !message.contains("42"));
    }
}
