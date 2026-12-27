//! An HL7 v2 message in ER7, read: the encoding characters its `MSH`
//! declares, as the ER7 shape's one reader of the `MSH` reads them
//! (`er7_shape::encoding`), and its segments walked one at a time by the
//! Foundation's one segment walk (`message::segment`), which the ER7 shape
//! sections by too:
//! every line break ends a segment, an empty line is none, nothing but line
//! breaks stands between two, and the last segment ends where the text
//! does. What reads one field cuts only its
//! segment and walks the rest uncut ([`Message::walk`]), and
//! [`Message::parse`] cuts every segment into its fields: one walk, so a
//! message is refused in the same words, at the same segment, by both.

use std::borrow::Cow;

use contract::{ContractError, ValidationIssue};
use message::segment::Walk;

use crate::malformed;

/// The encoding characters a message declares in MSH-1 and MSH-2, as text
/// reads and escapes them.
#[derive(Clone, Copy, Debug)]
pub struct Encoding {
    pub field: char,
    pub component: char,
    pub repetition: char,
    pub escape: char,
    pub subcomponent: char,
}

impl Encoding {
    /// The encoding characters HL7 v2 recommends, `|^~\&`: what an answer to
    /// a text that declares none is written with.
    pub const DEFAULT: Self = Self {
        field: '|',
        component: '^',
        repetition: '~',
        escape: '\\',
        subcomponent: '&',
    };

    /// What `text`'s `MSH` declares, as the ER7 shape reads it: the issue in
    /// the shape's words, placed at the identifier, MSH-1 or MSH-2 by the
    /// byte where it was found.
    ///
    /// # Errors
    /// The issue that makes it not an HL7 message: no `MSH` at its head, or
    /// MSH-1 or MSH-2 not ASCII and distinct.
    fn declared(text: &str) -> Result<([u8; 5], Self), ValidationIssue> {
        let declared = er7_shape::encoding(text.as_bytes()).map_err(|refused| {
            let at = match refused.offset.unwrap_or_default() {
                0..3 => "MSH",
                3 => "MSH-1",
                _ => "MSH-2",
            };
            malformed(refused.reason, at)
        })?;
        let [field, component, repetition, escape, subcomponent] = declared.map(char::from);
        let encoding = Self {
            field,
            component,
            repetition,
            escape,
            subcomponent,
        };
        Ok((declared, encoding))
    }

    /// `text` as the value it spells: the escape sequences HL7 v2 writes for
    /// its own characters (`\F\`, `\S\`, `\T\`, `\R\`, `\E\`) read back,
    /// any other sequence left as written. Borrowed where nothing is escaped.
    #[must_use]
    pub fn unescape<'t>(&self, text: &'t str) -> Cow<'t, str> {
        let e = self.escape;
        if !text.contains(e) {
            return Cow::Borrowed(text);
        }
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        while let Some((before, after)) = rest.split_once(e) {
            out.push_str(before);
            let mut sequence = after.chars();
            let read = match (sequence.next(), sequence.next()) {
                (Some('F'), Some(end)) if end == e => Some(self.field),
                (Some('S'), Some(end)) if end == e => Some(self.component),
                (Some('T'), Some(end)) if end == e => Some(self.subcomponent),
                (Some('R'), Some(end)) if end == e => Some(self.repetition),
                (Some('E'), Some(end)) if end == e => Some(e),
                _ => None,
            };
            if let Some(character) = read {
                out.push(character);
                rest = sequence.as_str();
            } else {
                out.push(e);
                rest = after;
            }
        }
        out.push_str(rest);
        Cow::Owned(out)
    }

    /// `value` as a field writes it: every one of the encoding characters
    /// escaped, the reverse of [`Encoding::unescape`]. Borrowed where none
    /// is in it.
    #[must_use]
    pub fn escape<'v>(&self, value: &'v str) -> Cow<'v, str> {
        let encoding = [
            self.escape,
            self.field,
            self.component,
            self.subcomponent,
            self.repetition,
        ];
        if !value.contains(encoding) {
            return Cow::Borrowed(value);
        }
        let mut out = String::with_capacity(value.len());
        for character in value.chars() {
            let letter = match character {
                c if c == self.escape => Some('E'),
                c if c == self.field => Some('F'),
                c if c == self.component => Some('S'),
                c if c == self.subcomponent => Some('T'),
                c if c == self.repetition => Some('R'),
                _ => None,
            };
            match letter {
                Some(letter) => {
                    out.push(self.escape);
                    out.push(letter);
                    out.push(self.escape);
                }
                None => out.push(character),
            }
        }
        Cow::Owned(out)
    }
}

/// A message read into segments and fields, enough to judge and to answer.
#[derive(Debug)]
pub struct Message<'a> {
    pub encoding: Encoding,
    /// Each segment's fields, the identifier at index 0. For `MSH` field 1 is
    /// the separator itself, so `MSH-9` is index 9 there as everywhere.
    pub segments: Vec<Vec<&'a str>>,
}

impl<'a> Message<'a> {
    /// `text`'s encoding characters, and its segments one at a time, in
    /// the order they lie.
    ///
    /// # Errors
    /// The issue that makes its head not an HL7 message's.
    pub fn walk(text: &'a str) -> Result<(Encoding, Segments<'a>), ValidationIssue> {
        let text = text.trim_end_matches(['\r', '\n']);
        let (declared, encoding) = Encoding::declared(text)?;
        // The shape's delimiters, and the last segment ends where the text
        // does.
        let delimiters = er7_shape::delimiters(declared).open_at_the_end();
        let segments = Segments {
            text,
            field: encoding.field,
            walk: Some(delimiters.walk(text.as_bytes())),
            ordinal: 0,
        };
        Ok((encoding, segments))
    }

    /// Read `text` as ER7.
    ///
    /// # Errors
    /// The one issue that makes it not an HL7 message.
    pub fn parse(text: &'a str) -> Result<Self, ValidationIssue> {
        let (encoding, walk) = Self::walk(text)?;
        let segments = walk
            .map(|lying| lying.map(|lying| lying.fields()))
            .collect::<Result<_, _>>()?;
        Ok(Self { encoding, segments })
    }

    /// Field `index` of the first segment named `id`, or empty.
    #[must_use]
    pub fn field(&self, id: &str, index: usize) -> &'a str {
        self.segments
            .iter()
            .find(|s| s.first() == Some(&id))
            .and_then(|s| s.get(index).copied())
            .unwrap_or_default()
    }

    /// MSH-9 as `CODE^EVENT`, its first two components.
    #[must_use]
    pub fn message_type(&self) -> (String, String) {
        let mut parts = self.field("MSH", 9).split(self.encoding.component);
        let mut next = || parts.next().unwrap_or_default().to_ascii_uppercase();
        (next(), next())
    }
}

/// A message's segments, one at a time, in the order they lie, as
/// [`Message::walk`] begins them. After a refusal it yields nothing.
#[derive(Clone, Debug)]
pub struct Segments<'a> {
    text: &'a str,
    field: char,
    /// None once the walk has ended.
    walk: Option<Walk<'a>>,
    /// How many segments were walked, the one at hand included.
    ordinal: usize,
}

impl<'a> Iterator for Segments<'a> {
    type Item = Result<Lying<'a>, ValidationIssue>;

    fn next(&mut self) -> Option<Self::Item> {
        let walked = self.walk.as_mut()?.next()?;
        self.ordinal = self.ordinal.saturating_add(1);
        let at = || format!("segment {}", self.ordinal);
        let lying = walked
            .map_err(|(reason, _)| malformed(reason, at()))
            .and_then(|walked| {
                let text = walked
                    .offset
                    .checked_add(walked.bytes.len())
                    .and_then(|end| self.text.get(walked.offset..end))
                    .ok_or_else(|| malformed("a segment lies outside the message", at()))?;
                Lying::cut(text, walked.tag, self.field)
                    .map_err(|refused| malformed(refused.message, at()))
            });
        if lying.is_err() {
            self.walk = None;
        }
        Some(lying)
    }
}

/// One segment as it lies in the message: its text, cut into fields only
/// when asked.
#[derive(Clone, Copy, Debug)]
pub struct Lying<'a> {
    text: &'a str,
    field: char,
}

impl<'a> Lying<'a> {
    /// `text`, one segment, its identifier — what stands before its first
    /// field separator — held to three letters or digits, and an `MSH`'s to
    /// its separator. `tagged` is the run of letters and digits the walk
    /// read it opening with: the identifier where the separator or the end
    /// follows it.
    fn cut(text: &'a str, tagged: &str, field: char) -> Result<Self, ContractError> {
        let after = text.as_bytes().get(3).map(|&byte| char::from(byte));
        if tagged.len() != 3 || after.is_some_and(|after| after != field) {
            let identifier = text.split(field).next().unwrap_or_default();
            let refused = format!("{identifier:?} is not a segment identifier");
            return Err(ContractError::new(refused));
        }
        // MSH-1 is the separator after the identifier, ASCII.
        if tagged == "MSH" && after.is_none() {
            return Err(ContractError::new("an MSH segment lacks its separator"));
        }
        Ok(Self { text, field })
    }

    /// The segment's identifier: `MSH`, `PID`, `OBX`, its three ASCII
    /// characters, as [`Lying::cut`] held it.
    #[must_use]
    pub fn identifier(&self) -> &'a str {
        let text: &'a str = self.text;
        text.get(..3).unwrap_or_default()
    }

    /// The `MSH`'s separator after its identifier, ASCII, as [`Lying::cut`]
    /// held it.
    fn separator(&self) -> Option<&'a str> {
        let text: &'a str = self.text;
        text.get(3..4)
    }

    /// The segment's fields as written, the identifier at index 0. For
    /// `MSH` field 1 is the separator itself, put back where it stands, so
    /// `MSH-9` is index 9 there as everywhere.
    #[must_use]
    pub fn fields(&self) -> Vec<&'a str> {
        let text: &'a str = self.text;
        let mut fields: Vec<&'a str> = text.split(self.field).collect();
        if self.identifier() == "MSH"
            && let Some(separator) = self.separator()
        {
            fields.insert(1, separator);
        }
        fields
    }

    /// Field `n` as [`Lying::fields`] counts it, cutting no other.
    #[must_use]
    pub fn field(&self, n: usize) -> Option<&'a str> {
        let text: &'a str = self.text;
        let msh = self.identifier() == "MSH";
        match n {
            1 if msh => self.separator(),
            n if msh && n > 1 => text.split(self.field).nth(n.checked_sub(1)?),
            n => text.split(self.field).nth(n),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::assert_matches;

    const ADT: &str = "MSH|^~\\&|LAB|HOSP|EMR|CLINIC|20260908103000||ADT^A01|MSG0001|P|2.5\r\
PID|1||123456^^^HOSP^MR||DOE^JOHN||19800101|M\rPV1|1|I|WARD^101^A\r";

    const DECLARED: &str = "the MSH should declare the encoding characters";
    const PARSED: &str = "the message should parse";
    const SOUND: &str = "the segment should be sound";
    const NEXT: &str = "a segment should lie next";

    #[test]
    fn a_walk_yields_a_segment_at_a_time_and_cuts_one_field_only_when_asked() {
        let (encoding, mut walk) = Message::walk(ADT).expect(DECLARED);
        assert_eq!(encoding.component, '^');
        let msh = walk.next().expect(NEXT).expect(SOUND);
        assert_eq!(msh.identifier(), "MSH");
        assert_eq!(msh.field(1), Some("|"));
        assert_eq!(msh.field(2), Some("^~\\&"));
        assert_eq!(msh.field(9), Some("ADT^A01"));
        assert_eq!(msh.field(0), Some("MSH"));
        let pid = walk.next().expect(NEXT).expect(SOUND);
        assert_eq!(pid.field(5), Some("DOE^JOHN"));
        assert_eq!(pid.field(30), None);
        assert_eq!(walk.next().expect(NEXT).expect(SOUND).identifier(), "PV1");
        assert!(walk.next().is_none());
        // Every field the walk cuts is the one the whole message holds.
        let message = Message::parse(ADT).expect(PARSED);
        let (_, walk) = Message::walk(ADT).expect(DECLARED);
        for (lying, fields) in walk.zip(&message.segments) {
            let lying = lying.expect(SOUND);
            for (n, field) in fields.iter().enumerate() {
                assert_eq!(lying.field(n), Some(*field), "{}-{n}", fields[0]);
            }
            assert_eq!(lying.field(fields.len()), None);
        }
    }

    /// One reader of the `MSH`: the shape's, its refusal placed where the
    /// byte it names lies.
    #[test]
    fn the_head_is_read_by_the_shape_and_refused_in_its_words() {
        let (encoding, _) = Message::walk(ADT).expect(DECLARED);
        let declared = er7_shape::encoding(ADT.as_bytes()).expect(DECLARED);
        let read = [
            encoding.field,
            encoding.component,
            encoding.repetition,
            encoding.escape,
            encoding.subcomponent,
        ];
        assert_eq!(read, declared.map(char::from));
        let refused = |text: &str| {
            let issue =
                Message::parse(text).expect_err("what is not an HL7 message should be refused");
            (issue.message, issue.path.unwrap_or_default())
        };
        let placed = |message: &str, path: &str| (message.to_string(), path.to_string());
        assert_eq!(refused("PID|1\r"), placed("no MSH at the head", "MSH"));
        let short = "an MSH shorter than its encoding characters";
        assert_eq!(refused("MSH"), placed(short, "MSH-1"));
        assert_eq!(refused("MSH|^~"), placed(short, "MSH-2"));
        let repeated = "an MSH with an encoding character that is its field separator";
        assert_eq!(refused("MSH|^~|&|A\r"), placed(repeated, "MSH-2"));
    }

    #[test]
    fn escapes_are_read_back_and_borrow_where_there_are_none() {
        let (encoding, _) = Message::walk(ADT).expect(DECLARED);
        assert_matches!(encoding.escape("plain"), Cow::Borrowed("plain"));
        assert_matches!(encoding.unescape("plain"), Cow::Borrowed("plain"));
        let escaped = encoding.escape("a|b^c\\d");
        assert_eq!(escaped, "a\\F\\b\\S\\c\\E\\d");
        assert_eq!(encoding.unescape(&escaped), "a|b^c\\d");
        // A sequence HL7 v2 does not write for its own characters stays.
        assert_eq!(encoding.unescape("\\X0D\\"), "\\X0D\\");
    }

    #[test]
    fn every_line_break_ends_a_segment_and_the_last_may_end_with_the_text() {
        let lines = "MSH|^~\\&|A|B\r\n\nPID|1\nPV1|1";
        let message = Message::parse(lines).expect(PARSED);
        let identifiers: Vec<&str> = message.segments.iter().map(|s| s[0]).collect();
        assert_eq!(identifiers, ["MSH", "PID", "PV1"]);
        assert_eq!(message.field("PV1", 1), "1");
    }

    #[test]
    fn a_walk_refuses_at_the_segment_it_reaches_and_ends_there() {
        let (_, mut walk) =
            Message::walk("MSH|^~\\&|A\rPID|1\rBAD SEGMENT|x\rPV1|1\r").expect(DECLARED);
        assert!(walk.next().expect(NEXT).is_ok());
        assert!(walk.next().expect(NEXT).is_ok());
        let refused = walk
            .next()
            .expect(NEXT)
            .expect_err("an identifier with a space should be refused");
        assert_eq!(
            refused.message,
            "\"BAD SEGMENT\" is not a segment identifier"
        );
        assert_eq!(refused.path.as_deref(), Some("segment 3"));
        assert!(walk.next().is_none(), "a walk ends where it refuses");
        // Only line breaks stand between two segments.
        let spaced = Message::parse("MSH|^~\\&|A\r PID|1\r")
            .expect_err("a space before a segment should be refused");
        assert_eq!(spaced.message, "\" PID\" is not a segment identifier");
        assert_eq!(spaced.path.as_deref(), Some("segment 2"));
    }
}
