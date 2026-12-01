//! Optional read-only attachments embedded in one completed bot reply.
use serde::Deserialize;

pub const FENCE: &str = "grove-bot-output";
pub(super) const INSTRUCTIONS: &str = r#"When producing a substantive standalone draft, briefing or supporting evidence, put the work in an openable attachment in this message. Include a short useful plain-language answer outside the attachment. Append one grove-bot-output fenced JSON object of the form {"attachments":[{"kind":"draft","title":"Waitlist email","content":"The full actual draft"},{"kind":"evidence","title":"Audience notes","content":"The relevant observed facts","source":"The source actually consulted"}]}. Kinds are draft, brief, and evidence; source is optional for drafts/briefs. Evidence needs an identifiable real source, and may cite notes the user actually provided. Never invent source material or evidence. Use at most six attachments, with up to 32 KiB of plain text or Markdown each. Ordinary conversation, questions, quiet results and unavailable sources need no attachments. Separate attachments from any grove-bot configuration block."#;

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Output {
    pub attachments: Vec<Attachment>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Draft,
    Brief,
    Evidence,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Attachment {
    pub kind: Kind,
    pub title: String,
    pub content: String,
    pub source: Option<String>,
}

pub fn from_message(raw: &str) -> Option<Output> {
    if !raw.contains("```grove-bot-output") || raw.len() > 256 * 1024 {
        return None;
    }
    let payload = crate::conversation_result::json_payload(raw, FENCE).ok()?;
    let output: Output = serde_json::from_value(payload).ok()?;
    if output.attachments.is_empty() || output.attachments.len() > 6 {
        return None;
    }
    for attachment in &output.attachments {
        if attachment.title.trim().is_empty()
            || attachment.title.chars().count() > 120
            || attachment.content.trim().is_empty()
            || attachment.content.len() > 32 * 1024
            || attachment
                .source
                .as_ref()
                .is_some_and(|s| s.trim().is_empty() || s.len() > 2048)
            || (attachment.kind == Kind::Evidence && attachment.source.is_none())
        {
            return None;
        }
    }
    Some(output)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    #[test]
    fn drafts_and_evidence_stay_on_the_originating_message() {
        let first = "Draft ready.\n```grove-bot-output\n{\"attachments\":[{\"kind\":\"draft\",\"title\":\"Email\",\"content\":\"First version.\"},{\"kind\":\"evidence\",\"title\":\"Audience\",\"content\":\"Local readers.\",\"source\":\"Your notes\"}]}\n```";
        let second = first.replace("First version.", "Updated version.");
        assert_eq!(
            from_message(first).unwrap().attachments[0].content,
            "First version."
        );
        assert_eq!(
            from_message(&second).unwrap().attachments[0].content,
            "Updated version."
        );
        assert_eq!(
            super::super::display_message("agentMessage", first),
            "Draft ready."
        );
        let invalid = first.replace(",\"source\":\"Your notes\"", "");
        assert!(from_message(&invalid).is_none());
        assert_eq!(
            super::super::display_message("agentMessage", &invalid),
            invalid
        );
        let mixed = format!("{first}\n```grove-bot\n{{}}\n```");
        assert_eq!(from_message(&mixed).unwrap().attachments.len(), 2);
        assert_eq!(
            super::super::display_message("agentMessage", &mixed),
            "Draft ready."
        );
    }
}
