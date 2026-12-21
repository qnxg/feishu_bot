use bot_core::message::MessageContent;

pub(super) fn text_content(data: &[u8]) -> anyhow::Result<MessageContent> {
    Ok(MessageContent::Text {
        text: std::str::from_utf8(data)?.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_text_preserves_json_as_text() -> anyhow::Result<()> {
        let text = r#"{"id":5313,"desc":"普通文本中的JSON"}"#;
        let body = text_content(text.as_bytes())?;
        assert!(matches!(body, MessageContent::Text { text: body } if body == text));
        Ok(())
    }
}
