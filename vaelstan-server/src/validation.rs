//! Typed validation for first-party JSON request bodies.
//!
//! The chat endpoint reads its body itself (never through the framework
//! input tree) and validates it here into a typed [`TurnRequest`] before
//! any authorization, conversation lookup, or provider work happens.
//! Validation failures accumulate every field problem found and are
//! reported as a bounded [`FieldErrors`] map in the shared error envelope
//! (see [`crate::api`]); messages are generic and never echo values, so
//! prompts and credentials can never leak through an error body. The
//! pieces here — object parsing that preserves duplicate keys, bounded
//! field errors, and per-field extraction helpers — are the reusable
//! pattern for future first-party JSON bodies in this service.
//!
//! Wire semantics stated once, applied in [`validate_turn_request`]:
//!
//! - Missing vs explicit `null` differ per field and are documented on
//!   [`TurnRequest`]. Nothing is coerced (`""` is present-and-invalid
//!   where a field has a non-empty or charset rule).
//! - Unknown keys are rejected, one field error per unknown key — this
//!   is a hand-written first-party API, so a typo must fail loudly.
//! - Duplicate keys are rejected (the raw pairs are preserved by
//!   [`parse_object`], which a plain `serde_json::Value` parse would
//!   silently collapse to the last value).
//! - Malformed JSON and trailing data after the JSON value carry no
//!   field errors (no field can be trusted); a well-formed non-object
//!   body reports a single `_body` field error.

use std::collections::BTreeMap;
use std::fmt;

use serde::de::{MapAccess, Visitor};
use serde::{Deserialize, Deserializer};
use serde_json::Value;

use crate::config::{MAX_PROMPT_BYTES, MAX_TURN_ID_CHARS};
use crate::security::is_conversation_id;

/// Maximum number of entries in a [`FieldErrors`] map.
pub const MAX_FIELD_ERRORS: usize = 16;
/// Approximate maximum serialized size, in bytes, of a [`FieldErrors`]
/// map. Entries that would exceed it are dropped (earliest wins).
pub const MAX_FIELD_ERROR_BYTES: usize = 4096;
/// Maximum field-name length, in bytes, echoed as a key. Longer or
/// control-containing names collapse to `_unknown` so the error body
/// stays bounded and never echoes arbitrary input.
pub const MAX_FIELD_NAME_BYTES: usize = 128;

/// Field error: the field is required but missing.
pub const MSG_REQUIRED: &str = "is required";
/// Field error: the field is present but not a string (including `null`
/// where `null` is not an accepted absence marker).
pub const MSG_MUST_BE_STRING: &str = "must be a string";
/// Field error: the key is not part of this body's schema.
pub const MSG_UNKNOWN_FIELD: &str = "unknown field";
/// Field error: the key appears more than once in the JSON object.
pub const MSG_DUPLICATE_FIELD: &str = "duplicate field";
/// Field error: the value is empty (after trimming, where documented).
pub const MSG_NOT_EMPTY: &str = "must not be empty";
/// Body error: the JSON value is not an object.
pub const MSG_MUST_BE_OBJECT: &str = "must be a JSON object";

/// Key under which oversized/control-containing field names, and the
/// non-object-body error, are reported.
const ANONYMOUS_FIELD: &str = "_unknown";
const BODY_FIELD: &str = "_body";

fn sanitize_field_name(field: String) -> String {
    if field.is_empty() || field.len() > MAX_FIELD_NAME_BYTES || field.chars().any(char::is_control)
    {
        ANONYMOUS_FIELD.to_owned()
    } else {
        field
    }
}

fn approx_encoded_len(fields: &BTreeMap<String, Vec<String>>) -> usize {
    fields
        .iter()
        .map(|(field, messages)| {
            field.len() + 4 + messages.iter().map(|m| m.len() + 4).sum::<usize>()
        })
        .sum()
}

/// A bounded, generic collection of per-field validation messages:
/// wire field name → messages. Bounded by [`MAX_FIELD_ERRORS`] entries
/// and approximately [`MAX_FIELD_ERROR_BYTES`] serialized bytes (closest
/// earlier entries win); messages are deduplicated per field. Serializes
/// in the same field → `[messages]` shape as Laravel's `InvalidInput`,
/// so a future move to framework rules stays mechanical.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FieldErrors {
    fields: BTreeMap<String, Vec<String>>,
}

impl FieldErrors {
    /// An empty collection (renders as no `fields` member at all).
    pub fn new() -> Self {
        Self::default()
    }

    /// The `fields` map for a well-formed JSON body that is not an object.
    pub fn object_required() -> Self {
        let mut errors = Self::new();
        errors.add(BODY_FIELD, MSG_MUST_BE_OBJECT);
        errors
    }

    /// Records `message` for `field`, subject to the bounds documented on
    /// the type. `field` is a wire name (never a value); oversized or
    /// control-containing names collapse to `_unknown`.
    pub fn add(&mut self, field: impl Into<String>, message: impl Into<String>) {
        let field = sanitize_field_name(field.into());
        let message = message.into();
        let budget_used = approx_encoded_len(&self.fields);
        if budget_used + field.len() + message.len() + 16 > MAX_FIELD_ERROR_BYTES {
            return;
        }
        match self.fields.get_mut(&field) {
            Some(messages) => {
                if !messages.contains(&message) {
                    messages.push(message);
                }
            }
            None => {
                if self.fields.len() >= MAX_FIELD_ERRORS {
                    return;
                }
                self.fields.insert(field, vec![message]);
            }
        }
    }

    /// Whether no field errors have been recorded. An empty collection
    /// is omitted from the error envelope entirely.
    pub fn is_empty(&self) -> bool {
        self.fields.is_empty()
    }

    /// Number of field entries recorded (≤ [`MAX_FIELD_ERRORS`]).
    pub fn len(&self) -> usize {
        self.fields.len()
    }

    /// The messages recorded for `field`, if any.
    pub fn get(&self, field: &str) -> Option<&[String]> {
        self.fields.get(field).map(Vec::as_slice)
    }

    /// Renders the map as a JSON object of field → `[messages]`.
    pub fn to_json(&self) -> Value {
        let mut obj = serde_json::Map::new();
        for (field, messages) in &self.fields {
            obj.insert(
                field.clone(),
                Value::Array(messages.iter().map(|m| Value::String(m.clone())).collect()),
            );
        }
        Value::Object(obj)
    }
}

/// Why a request body is not a JSON object at all. Both variants map to
/// the same `400 invalid_request` envelope; they differ only in whether
/// field errors can be reported (see [`InvalidRequest`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BodyParseError {
    /// Not well-formed JSON (including trailing data after the value).
    MalformedJson,
    /// Well-formed JSON, but not an object.
    NotAnObject,
}

/// Parses a request body as a JSON object, preserving every key/value
/// pair in wire order — including duplicates, which
/// [`validate_turn_request`] then rejects per key. Trailing data after
/// the JSON value is malformed, matching `serde_json::from_slice`.
pub fn parse_object(body: &[u8]) -> Result<Vec<(String, Value)>, BodyParseError> {
    let value: Value = serde_json::from_slice(body).map_err(|_| BodyParseError::MalformedJson)?;
    if !value.is_object() {
        return Err(BodyParseError::NotAnObject);
    }
    let pairs: ObjectPairs =
        serde_json::from_slice(body).map_err(|_| BodyParseError::MalformedJson)?;
    Ok(pairs.0)
}

/// Object pairs with duplicates preserved; a plain `Value` parse would
/// keep only the last value per key.
struct ObjectPairs(Vec<(String, Value)>);

impl<'de> Deserialize<'de> for ObjectPairs {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct PairsVisitor;

        impl<'de> Visitor<'de> for PairsVisitor {
            type Value = ObjectPairs;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a JSON object")
            }

            fn visit_map<A>(self, mut access: A) -> Result<Self::Value, A::Error>
            where
                A: MapAccess<'de>,
            {
                let mut pairs = Vec::new();
                while let Some((key, value)) = access.next_entry::<String, Value>()? {
                    pairs.push((key, value));
                }
                Ok(ObjectPairs(pairs))
            }
        }

        deserializer.deserialize_map(PairsVisitor)
    }
}

/// The key/value pairs of one parsed JSON object body, with lookup
/// helpers for validators. Duplicate detection is
/// [`ObjectFields::validate_keys`]' job: call it before extracting
/// fields, and extraction then reads the first occurrence.
pub struct ObjectFields<'a> {
    pairs: &'a [(String, Value)],
}

impl<'a> ObjectFields<'a> {
    /// Wraps raw pairs from [`parse_object`].
    pub fn new(pairs: &'a [(String, Value)]) -> Self {
        Self { pairs }
    }

    /// The first value sent under `name`, if any occurrence exists.
    pub fn get(&self, name: &str) -> Option<&Value> {
        self.pairs
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value)
    }

    /// How many times `name` appears in the object.
    pub fn occurrences(&self, name: &str) -> usize {
        self.pairs.iter().filter(|(key, _)| key == name).count()
    }

    /// Records one error per unknown key (`known` names the schema) and
    /// one per repeated key, under the key's own wire name. Call before
    /// extracting fields so extraction may assume single occurrences.
    pub fn validate_keys(&self, known: &[&str], errors: &mut FieldErrors) {
        let mut seen: Vec<&str> = Vec::new();
        for (key, _) in self.pairs {
            if seen.contains(&key.as_str()) {
                continue;
            }
            seen.push(key.as_str());
            if self.occurrences(key) > 1 {
                errors.add(key.clone(), MSG_DUPLICATE_FIELD);
            }
            if !known.contains(&key.as_str()) {
                errors.add(key.clone(), MSG_UNKNOWN_FIELD);
            }
        }
    }
}

/// Extracts a required string field: records an error and returns
/// `None` when the field is missing ([`MSG_REQUIRED`]) or is not a
/// string (`null` included, [`MSG_MUST_BE_STRING`]). On success the
/// string is returned verbatim — no trimming or coercion.
pub fn required_string(
    fields: &ObjectFields<'_>,
    name: &str,
    errors: &mut FieldErrors,
) -> Option<String> {
    match fields.get(name) {
        None => {
            errors.add(name, MSG_REQUIRED);
            None
        }
        Some(Value::String(value)) => Some(value.clone()),
        Some(_) => {
            errors.add(name, MSG_MUST_BE_STRING);
            None
        }
    }
}

/// Result of extracting an optional string field for which an explicit
/// JSON `null` means the same as omitting the field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OptionalNullableString {
    /// Omitted, or explicitly `null`.
    Absent,
    /// Present as a string (returned verbatim).
    Present(String),
    /// Present but not a string/`null`; an error was recorded.
    Invalid,
}

/// Extracts an optional string field where missing and explicit `null`
/// are equivalent (both [`OptionalNullableString::Absent`]) and any
/// other non-string is a [`MSG_MUST_BE_STRING`] error. Callers that do
/// not want `null` ≡ missing use [`required_string`] instead.
pub fn optional_nullable_string(
    fields: &ObjectFields<'_>,
    name: &str,
    errors: &mut FieldErrors,
) -> OptionalNullableString {
    match fields.get(name) {
        None | Some(Value::Null) => OptionalNullableString::Absent,
        Some(Value::String(value)) => OptionalNullableString::Present(value.clone()),
        Some(_) => {
            errors.add(name, MSG_MUST_BE_STRING);
            OptionalNullableString::Invalid
        }
    }
}

/// The validated `POST /api/chat/turns` body. Every guarantee below is
/// established by [`validate_turn_request`] before handlers rely on it.
///
/// - `conversation`: a server-issued id shape, or `None` — `None` covers
///   both an omitted field and an explicit JSON `null`, which are
///   equivalent for this field only. `""` is present-and-invalid, never
///   coerced to absent.
/// - `turn_id`: 1–128 characters from `[A-Za-z0-9._-]` (the idempotency
///   key; see the crate README for repeat semantics).
/// - `text`: at most [`MAX_PROMPT_BYTES`] bytes, non-empty after
///   trimming. Preserved verbatim — trimming is only the emptiness
///   test, the prompt reaches the provider exactly as sent.
///
/// Constructing this type by hand bypasses validation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TurnRequest {
    /// Server-issued conversation id, or `None` for a new conversation
    /// (omitted field and explicit `null` are equivalent).
    pub conversation: Option<String>,
    /// Client-chosen single-use idempotency key.
    pub turn_id: String,
    /// Prompt text, verbatim as sent.
    pub text: String,
}

/// Why a request body is not a [`TurnRequest`]. The first variant
/// carries no fields (malformed JSON / trailing data: nothing can be
/// trusted); the second carries every field error found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InvalidRequest {
    /// Body is not well-formed JSON, or has trailing data after the
    /// JSON value.
    MalformedJson,
    /// Body is a JSON object (or a non-object JSON value) whose fields
    /// failed validation; see [`FieldErrors`].
    Fields(FieldErrors),
}

impl InvalidRequest {
    /// The field errors to render, if this variant carries any.
    pub fn fields(&self) -> Option<&FieldErrors> {
        match self {
            InvalidRequest::MalformedJson => None,
            InvalidRequest::Fields(errors) => Some(errors),
        }
    }
}

const TURN_REQUEST_FIELDS: [&str; 3] = ["conversation", "turn_id", "text"];

fn add_turn_id_errors(turn_id: &str, errors: &mut FieldErrors) {
    if turn_id.is_empty() {
        errors.add("turn_id", MSG_NOT_EMPTY);
    }
    if turn_id.chars().count() > MAX_TURN_ID_CHARS {
        errors.add(
            "turn_id",
            format!("must be at most {MAX_TURN_ID_CHARS} characters"),
        );
    }
    if !turn_id
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    {
        errors.add(
            "turn_id",
            "must contain only letters, digits, '.', '_' or '-'",
        );
    }
}

/// Validates a raw `POST /api/chat/turns` body into a typed
/// [`TurnRequest`], collecting every field error. Unknown keys and
/// duplicate keys are field errors under their own names; `conversation`
/// accepts an explicit `null` as equivalent to omitting it (and only
/// that field does); `text` is preserved verbatim. Never echoes values
/// in messages. Semantic shape checks here are validation only —
/// existence and cookie binding remain the handler's authorization step.
pub fn validate_turn_request(body: &[u8]) -> Result<TurnRequest, InvalidRequest> {
    let pairs = parse_object(body).map_err(|error| match error {
        BodyParseError::MalformedJson => InvalidRequest::MalformedJson,
        BodyParseError::NotAnObject => InvalidRequest::Fields(FieldErrors::object_required()),
    })?;
    let fields = ObjectFields::new(&pairs);
    let mut errors = FieldErrors::new();
    fields.validate_keys(&TURN_REQUEST_FIELDS, &mut errors);

    let turn_id = required_string(&fields, "turn_id", &mut errors);
    if let Some(turn_id) = turn_id.as_deref() {
        add_turn_id_errors(turn_id, &mut errors);
    }

    let text = required_string(&fields, "text", &mut errors);
    if let Some(text) = text.as_deref() {
        if text.trim().is_empty() {
            errors.add("text", MSG_NOT_EMPTY);
        }
        if text.len() > MAX_PROMPT_BYTES {
            errors.add("text", format!("must be at most {MAX_PROMPT_BYTES} bytes"));
        }
    }

    let mut conversation = None;
    if let OptionalNullableString::Present(id) =
        optional_nullable_string(&fields, "conversation", &mut errors)
    {
        if is_conversation_id(&id) {
            conversation = Some(id);
        } else {
            errors.add("conversation", "must be a valid conversation id");
        }
    }

    if !errors.is_empty() {
        return Err(InvalidRequest::Fields(errors));
    }
    match (turn_id, text) {
        (Some(turn_id), Some(text)) => Ok(TurnRequest {
            conversation,
            turn_id,
            text,
        }),
        // Missing/invalid extraction always records a field error, so
        // reaching here with `None` and no errors is impossible; fail
        // closed as a field-less rejection rather than panicking.
        _ => Err(InvalidRequest::MalformedJson),
    }
}

#[cfg(test)]
mod tests {
    // Unit tests, permitted case (§ Testing: integration first): exact
    // assertions on a parser and its bounds, reachable only verbosely
    // through the public HTTP path. The same behaviours are covered
    // again end-to-end in `tests/chat_http.rs`.

    use super::*;

    fn fields_of(body: &str) -> FieldErrors {
        match validate_turn_request(body.as_bytes()) {
            Err(InvalidRequest::Fields(errors)) => errors,
            other => panic!("expected field errors, got {other:?}"),
        }
    }

    #[test]
    fn valid_minimal_body() {
        let req = validate_turn_request(br#"{"turn_id":"t1","text":"hi"}"#).unwrap();
        assert_eq!(req.conversation, None);
        assert_eq!(req.turn_id, "t1");
        assert_eq!(req.text, "hi");
    }

    #[test]
    fn null_conversation_is_absent_but_empty_string_is_invalid() {
        let req =
            validate_turn_request(br#"{"conversation":null,"turn_id":"t1","text":"hi"}"#).unwrap();
        assert_eq!(req.conversation, None);
        let errors = fields_of(r#"{"conversation":"","turn_id":"t1","text":"hi"}"#);
        assert_eq!(
            errors.get("conversation").unwrap(),
            ["must be a valid conversation id"]
        );
    }

    #[test]
    fn text_is_preserved_verbatim() {
        let req = validate_turn_request(br#"{"turn_id":"t1","text":"  hi  "}"#).unwrap();
        assert_eq!(req.text, "  hi  ");
    }

    #[test]
    fn collects_every_field_error() {
        let errors = fields_of(r#"{"turn_id":42,"text":"   ","model":"x","model2":1}"#);
        assert_eq!(errors.get("turn_id").unwrap(), [MSG_MUST_BE_STRING]);
        assert_eq!(errors.get("text").unwrap(), [MSG_NOT_EMPTY]);
        assert_eq!(errors.get("model").unwrap(), [MSG_UNKNOWN_FIELD]);
        assert_eq!(errors.get("model2").unwrap(), [MSG_UNKNOWN_FIELD]);
        assert_eq!(errors.len(), 4);
    }

    #[test]
    fn missing_and_null_required_fields() {
        let errors = fields_of(r#"{}"#);
        assert_eq!(errors.get("turn_id").unwrap(), [MSG_REQUIRED]);
        assert_eq!(errors.get("text").unwrap(), [MSG_REQUIRED]);
        let errors = fields_of(r#"{"turn_id":null,"text":null}"#);
        assert_eq!(errors.get("turn_id").unwrap(), [MSG_MUST_BE_STRING]);
        assert_eq!(errors.get("text").unwrap(), [MSG_MUST_BE_STRING]);
    }

    #[test]
    fn turn_id_rules() {
        let errors = fields_of(r#"{"turn_id":"","text":"hi"}"#);
        assert_eq!(errors.get("turn_id").unwrap(), [MSG_NOT_EMPTY]);
        let errors = fields_of(r#"{"turn_id":"has space","text":"hi"}"#);
        assert!(errors.get("turn_id").unwrap()[0].contains("must contain only"));
        let long = format!(r#"{{"turn_id":"{}","text":"hi"}}"#, "a".repeat(129));
        let errors = fields_of(&long);
        assert!(errors.get("turn_id").unwrap()[0].contains("128"));
    }

    #[test]
    fn oversized_text_is_a_field_error() {
        let body = format!(r#"{{"turn_id":"t","text":"{}"}}"#, "x".repeat(8_001));
        let errors = fields_of(&body);
        assert!(errors.get("text").unwrap()[0].contains("8000"));
    }

    #[test]
    fn duplicate_keys_are_field_errors_not_last_wins() {
        let errors = fields_of(r#"{"turn_id":"a","turn_id":"b","text":"hi"}"#);
        assert_eq!(errors.get("turn_id").unwrap(), [MSG_DUPLICATE_FIELD]);
    }

    #[test]
    fn malformed_and_trailing_and_non_object_bodies() {
        assert_eq!(
            validate_turn_request(b"{not json"),
            Err(InvalidRequest::MalformedJson)
        );
        assert_eq!(
            validate_turn_request(br#"{"turn_id":"t","text":"hi"} trailing"#),
            Err(InvalidRequest::MalformedJson)
        );
        let errors = fields_of("[1,2,3]");
        assert_eq!(errors.get("_body").unwrap(), [MSG_MUST_BE_OBJECT]);
    }

    #[test]
    fn field_errors_are_bounded() {
        let mut errors = FieldErrors::new();
        for i in 0..40 {
            errors.add(format!("field{i}"), MSG_UNKNOWN_FIELD);
        }
        assert_eq!(errors.len(), MAX_FIELD_ERRORS);

        let mut errors = FieldErrors::new();
        errors.add("x".repeat(500), MSG_UNKNOWN_FIELD);
        assert!(errors.get(ANONYMOUS_FIELD).is_some());
        assert_eq!(errors.len(), 1);

        let mut errors = FieldErrors::new();
        errors.add("big", "y".repeat(MAX_FIELD_ERROR_BYTES + 1));
        assert!(errors.is_empty(), "an entry alone over budget is dropped");

        let big_key_errors = fields_of(&format!(
            r#"{{"{}":1,"turn_id":"t","text":"hi"}}"#,
            "z".repeat(500)
        ));
        let json = big_key_errors.to_json();
        assert!(json.to_string().len() <= MAX_FIELD_ERROR_BYTES);
    }
}
