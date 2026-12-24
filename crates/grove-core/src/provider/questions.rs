//! Live question decoding, validation and provider-specific response payloads.

use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;

/// A live provider request. Answers are deliberately never persisted in SavedSession.
#[derive(Clone, Debug, PartialEq, serde::Serialize, Deserialize)]
pub struct QuestionRequest {
    pub id: Value,
    pub questions: Vec<Question>,
    pub title: Option<String>,
    #[serde(skip)]
    pub(crate) claude_input: Option<Value>,
    pub(crate) source: QuestionSource,
    pub(crate) instance: u64,
}
#[derive(Clone, Debug, PartialEq, serde::Serialize, Deserialize)]
pub(crate) enum QuestionSource {
    ServerRequest,
    AsyncMessage,
}
#[derive(Clone, Debug, PartialEq, serde::Serialize, Deserialize)]
pub struct Question {
    pub id: String,
    pub header: String,
    pub text: String,
    pub options: Vec<QuestionOption>,
    pub multiple: bool,
    pub allow_custom: bool,
    pub secret: bool,
    pub kind: QuestionKind,
    pub placeholder: Option<String>,
    pub description: Option<String>,
}
impl Question {
    pub fn validate_answer(&self, values: Option<&[String]>) -> Result<(), String> {
        let values = values.ok_or("Answer every question before submitting")?;
        if values.is_empty()
            || (!self.multiple && values.len() != 1)
            || values.iter().enumerate().any(|(i, value)| {
                value.trim().is_empty()
                    || values[..i].contains(value)
                    || (!self.allow_custom && !self.options.iter().any(|o| o.label == *value))
            })
        {
            return Err("Choose or enter a valid answer for every question".into());
        }
        if let QuestionKind::Number(number) = &self.kind {
            let text = values[0].trim();
            let unsigned = text.strip_prefix('-').unwrap_or(text);
            let mut pieces = unsigned.split('.');
            let whole = pieces.next().unwrap_or_default();
            let fraction = pieces.next();
            let decimal = !whole.is_empty()
                && whole.bytes().all(|byte| byte.is_ascii_digit())
                && fraction.is_none_or(|part| {
                    !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit())
                })
                && pieces.next().is_none();
            let Some(value) = text.parse::<f64>().ok().filter(|value| {
                decimal && value.is_finite() && *value >= number.min && *value <= number.max
            }) else {
                return Err(format!(
                    "Enter a number between {} and {}",
                    number.min, number.max
                ));
            };
            if let Some(step) = number.step {
                if !number.on_step(value) {
                    return Err(format!(
                        "Use increments of {step} starting at {}",
                        number.min
                    ));
                }
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, Deserialize)]
pub enum QuestionKind {
    Choice,
    Text,
    Number(QuestionNumber),
}
#[derive(Clone, Debug, PartialEq, serde::Serialize, Deserialize)]
pub struct QuestionNumber {
    pub min: f64,
    pub max: f64,
    pub step: Option<f64>,
    pub default_value: Option<f64>,
    pub unit: Option<String>,
}

impl QuestionNumber {
    // A decimal step can land just above or below an integer in binary arithmetic.
    fn position(&self, value: f64, step: f64) -> f64 {
        let position = (value - self.min) / step;
        let nearest = position.round();
        let tolerance = 8. * f64::EPSILON * (value.abs() + self.min.abs() + step) / step;
        if (position - nearest).abs() <= tolerance.min(0.000001) {
            nearest
        } else {
            position
        }
    }

    fn on_step(&self, value: f64) -> bool {
        self.step
            .is_none_or(|step| self.position(value, step).fract() == 0.)
    }

    /// Move to the next permitted value, including from an empty or off-step draft.
    pub fn adjusted(&self, draft: &str, increase: bool) -> Option<String> {
        let step = self.step.unwrap_or(1.);
        let current = draft.trim().parse::<f64>().ok().filter(|v| v.is_finite());
        let end = self.position(self.max, step).floor();
        if !end.is_finite() || end < 0. {
            return None;
        }
        let index = match current {
            Some(value) if increase => self.position(value, step).floor() + 1.,
            Some(value) => self.position(value, step).ceil() - 1.,
            None if increase => 0.,
            None => end,
        }
        .clamp(0., end);
        let decimals = |n: f64| {
            n.to_string()
                .split_once('.')
                .map_or(0, |(_, fraction)| fraction.len())
        };
        let precision = decimals(self.min).max(decimals(step));
        let next = format!("{:.precision$}", self.min + step * index);
        let value = next.parse::<f64>().ok()?;
        (value.is_finite()
            && value >= self.min
            && value <= self.max
            && self.on_step(value)
            && current != Some(value))
        .then_some(next)
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, Deserialize)]
pub struct QuestionOption {
    pub label: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub preview: Option<String>,
}
pub type QuestionAnswers = HashMap<String, Vec<String>>;
impl QuestionRequest {
    /// Local identity of this request, including when a provider ID is reused.
    pub fn instance(&self) -> u64 {
        self.instance
    }

    /// Async message questions remain live after their originating turn ends.
    pub fn turn_bound(&self) -> bool {
        self.source != QuestionSource::AsyncMessage
    }

    // Async questions are assistant-message metadata, not pending JSON-RPC requests.
    // Their answers enter the conversation as ordinary user input.
    pub(crate) fn from_async_message(item: &Value) -> Option<Self> {
        if item["type"] != "agentMessage"
            || item["delivery"] != "async"
            || item["groveQuestionResolved"] == true
        {
            return None;
        }
        let id = item["id"].as_str()?.to_owned();
        let rows = item["questions"].as_array()?;
        let normalized = rows.iter().enumerate().map(|(index, row)| {
            json!({"id":index.to_string(),"question":row["title"],"isOther":true,
                "options":row["options"].as_array().map(|options| options.iter().map(|label| json!({"label":label})).collect::<Vec<_>>())})
        }).collect::<Vec<_>>();
        let mut request = Self::parse(json!(id), &json!({"questions":normalized}), false).ok()?;
        request.source = QuestionSource::AsyncMessage;
        Some(request)
    }
    pub(crate) fn answer_text(&self, answers: &QuestionAnswers) -> String {
        self.questions
            .iter()
            .map(|question| format!("{}\n{}", question.text, answers[&question.id].join(", ")))
            .collect::<Vec<_>>()
            .join("\n\n")
    }
    pub(crate) fn answer_echo_layout(
        &self,
        text: &str,
        answers: &QuestionAnswers,
    ) -> Option<Value> {
        if self.questions.iter().any(|question| question.secret) {
            return None;
        }
        let lengths: Vec<_> = self
            .questions
            .iter()
            .map(|question| [question.text.len(), answers[&question.id].join(", ").len()])
            .collect();
        Some(json!({"digest": crate::visuals::digest(text.as_bytes()), "pairs": lengths}))
    }

    /// The ordinary user message emitted when answering an asynchronous question.
    /// Never retain secret answers for transcript deduplication.
    pub fn answer_echo_text(&self, answers: &QuestionAnswers) -> Option<String> {
        (self.source == QuestionSource::AsyncMessage
            && self.questions.iter().all(|question| !question.secret))
        .then(|| self.answer_text(answers))
    }
    /// Decode the app-server's structured input request without retaining answers.
    pub fn from_codex(id: Value, params: &Value) -> Result<Self, String> {
        Self::parse(id, params, false)
    }
    pub(crate) fn parse(id: Value, input: &Value, claude: bool) -> Result<Self, String> {
        if !(id.is_string() || id.is_number()) {
            return Err("Invalid question request identity".into());
        }
        let rows = input["questions"]
            .as_array()
            .filter(|rows| !rows.is_empty())
            .ok_or("The question request contains no questions")?;
        let mut questions = Vec::new();
        for row in rows {
            let text = row["question"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .ok_or("The question text is missing")?
                .to_owned();
            let key = if claude {
                Some(text.as_str())
            } else {
                row["id"].as_str()
            }
            .filter(|s| !s.trim().is_empty())
            .ok_or("The question identity is missing")?
            .to_owned();
            if questions.iter().any(|q: &Question| q.id == key) {
                return Err("The question request contains duplicate identities".into());
            }
            let options: Vec<QuestionOption> = if row["options"].is_null() {
                Vec::new()
            } else {
                serde_json::from_value(row["options"].clone())
                    .map_err(|_| "Invalid question choices")?
            };
            for (index, option) in options.iter().enumerate() {
                if option.label.trim().is_empty()
                    || options[..index].iter().any(|o| o.label == option.label)
                {
                    return Err("The question choices need unique nonempty labels".into());
                }
            }
            let kind = if claude {
                match row["kind"].as_str().unwrap_or("choice") {
                    "choice" => QuestionKind::Choice,
                    "text" => QuestionKind::Text,
                    "number" => {
                        let min = row["min"]
                            .as_f64()
                            .filter(|value| value.is_finite())
                            .ok_or("The numeric question minimum is missing")?;
                        let max = row["max"]
                            .as_f64()
                            .filter(|value| value.is_finite())
                            .ok_or("The numeric question maximum is missing")?;
                        let number_field = |key: &str| -> Result<Option<f64>, String> {
                            match row.get(key) {
                                None => Ok(None),
                                Some(value) => value
                                    .as_f64()
                                    .filter(|number| number.is_finite())
                                    .map(Some)
                                    .ok_or_else(|| {
                                        format!("The numeric question {key} must be a number")
                                    }),
                            }
                        };
                        let step = number_field("step")?;
                        let default_value = number_field("defaultValue")?;
                        if min >= max
                            || step.is_some_and(|value| !value.is_finite() || value <= 0.0)
                            || default_value.is_some_and(|value| {
                                !value.is_finite() || value < min || value > max
                            })
                        {
                            return Err("The numeric question constraints are invalid".into());
                        }
                        QuestionKind::Number(QuestionNumber {
                            min,
                            max,
                            step,
                            default_value,
                            unit: row["unit"].as_str().map(str::to_owned),
                        })
                    }
                    _ => return Err("Unsupported question kind".into()),
                }
            } else if options.is_empty() {
                QuestionKind::Text
            } else {
                QuestionKind::Choice
            };
            if !matches!(kind, QuestionKind::Choice)
                && (!options.is_empty() || row["multiSelect"] == true)
            {
                return Err("Text and number questions cannot have choices".into());
            }
            questions.push(Question {
                id: key,
                header: row["header"].as_str().unwrap_or_default().to_owned(),
                text,
                allow_custom: claude
                    || row["isOther"].as_bool().unwrap_or(false)
                    || options.is_empty(),
                multiple: claude && row["multiSelect"].as_bool().unwrap_or(false),
                secret: row["isSecret"].as_bool().unwrap_or(false),
                options,
                kind,
                placeholder: row["placeholder"].as_str().map(str::to_owned),
                description: row["description"].as_str().map(str::to_owned),
            });
        }
        Ok(Self {
            id,
            questions,
            title: input["title"].as_str().map(str::to_owned),
            claude_input: claude.then(|| input.clone()),
            source: QuestionSource::ServerRequest,
            instance: {
                static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
                NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            },
        })
    }
    pub fn validate(&self, answers: &QuestionAnswers) -> Result<(), String> {
        if answers.len() != self.questions.len() {
            return Err("Answer every question before submitting".into());
        }
        for question in &self.questions {
            question.validate_answer(answers.get(&question.id).map(Vec::as_slice))?;
        }
        Ok(())
    }
    pub(crate) fn codex_response(&self, answers: QuestionAnswers) -> Value {
        let answers: serde_json::Map<String, Value> = answers
            .into_iter()
            .map(|(key, answers)| (key, json!({"answers":answers})))
            .collect();
        json!({"answers":answers})
    }
    pub(crate) fn claude_response(&self, answers: QuestionAnswers) -> Value {
        let mut input = self.claude_input.clone().unwrap_or_else(|| json!({}));
        input["answers"] = answers
            .into_iter()
            .map(|(key, values)| (key, Value::String(values.join(", "))))
            .collect::<serde_json::Map<String, Value>>()
            .into();
        json!({"behavior":"allow","updatedInput":input})
    }
}
/// Ephemeral successful answer delivery; deliberately contains no answer content.
#[derive(Clone, Debug)]
pub struct QuestionAnswerAck {
    pub sequence: u64,
    pub id: Value,
    pub thread_id: Option<String>,
    pub turn_id: Option<String>,
}

impl super::Snapshot {
    pub(crate) fn apply_async_answer_layout(&self, item: &mut Value, turn: &str) {
        if item["type"] != "userMessage" {
            return;
        }
        if let Some(layout) = self
            .saved
            .items
            .iter()
            .rev()
            .find(|source| source["groveAnswerTurn"].as_str() == Some(turn))
            .and_then(|source| source.get("groveAnswerLayout"))
            .filter(|layout| echoed_question_pairs(&super::item_text(item), layout).is_some())
        {
            item["groveAnswerLayout"] = layout.clone();
        }
    }

    /// The echoed user item may precede or follow the turn/start acknowledgement.
    pub(crate) fn record_async_answer_layout(&mut self, id: &Value, turn: &str, layout: Value) {
        for item in &mut self.saved.items {
            if item["id"] == *id {
                item["groveAnswerTurn"] = json!(turn);
                item["groveAnswerLayout"] = layout.clone();
            } else if item["type"] == "userMessage"
                && item["groveTurnId"].as_str() == Some(turn)
                && echoed_question_pairs(&super::item_text(item), &layout).is_some()
            {
                item["groveAnswerLayout"] = layout.clone();
            }
        }
    }
}

/// Read the labeled parts of an acknowledged response from its unchanged message text.
pub fn echoed_question_pairs<'a>(text: &'a str, layout: &Value) -> Option<Vec<(&'a str, &'a str)>> {
    let lengths = layout["pairs"].as_array()?;
    if layout["digest"].as_str()? != crate::visuals::digest(text.as_bytes()) {
        return None;
    }
    let mut rest = text;
    let mut pairs = Vec::new();
    for lengths in lengths {
        if !pairs.is_empty() {
            rest = rest.strip_prefix("\n\n")?;
        }
        let (prompt, tail) = rest.split_at_checked(usize::try_from(lengths[0].as_u64()?).ok()?)?;
        let (answer, tail) = tail
            .strip_prefix('\n')?
            .split_at_checked(usize::try_from(lengths[1].as_u64()?).ok()?)?;
        pairs.push((prompt, answer));
        rest = tail;
    }
    (!pairs.is_empty() && rest.is_empty()).then_some(pairs)
}

#[test]
fn question_steps_follow_the_minimum_and_preserve_decimal_values() {
    let number = QuestionNumber {
        min: -0.2,
        max: 0.35,
        step: Some(0.1),
        default_value: None,
        unit: None,
    };
    assert_eq!(number.adjusted("", true).as_deref(), Some("-0.2"));
    assert_eq!(number.adjusted("", false).as_deref(), Some("0.3"));
    assert_eq!(number.adjusted("0.2", true).as_deref(), Some("0.3"));
    assert_eq!(number.adjusted("0.15", false).as_deref(), Some("0.1"));
    assert_eq!(number.adjusted("0.3", true), None);
    assert_eq!(number.adjusted("-0.2", false), None);
    let mut request = QuestionRequest::from_codex(
        json!("test"),
        &json!({"questions":[
            {"id":"delay","question":"Delay?"}
        ]}),
    )
    .unwrap();
    let q = &mut request.questions[0];
    q.kind = QuestionKind::Number(number);
    assert!(q.validate_answer(Some(&["0.3".into()])).is_ok());
    assert!(q.validate_answer(Some(&["0.25".into()])).is_err());
}
