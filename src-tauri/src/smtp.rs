//! Отправка писем через SMTP (SMTPS 465 или STARTTLS 587) тем же логином и паролем.

use std::time::Duration;

use lettre::message::header::{ContentType, HeaderName, HeaderValue};
use lettre::message::{Attachment, Mailbox, MultiPart, SinglePart};
use lettre::transport::smtp::authentication::Credentials;
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};

use crate::error::{AppError, Result};

pub struct OutgoingAttachment {
    pub name: String,
    pub content_type: String,
    pub data: Vec<u8>,
    /// `Some(...)` — картинка внутри текста письма (multipart/related, Content-ID);
    /// `None` — обычное вложение (Content-Disposition: attachment).
    pub content_id: Option<String>,
}

pub struct Outgoing {
    pub from_name: Option<String>,
    pub from_address: String,
    pub to: Vec<String>,
    pub cc: Vec<String>,
    /// Скрытая копия: попадает в конверт SMTP, но заголовок Bcc не уходит получателям.
    pub bcc: Vec<String>,
    pub subject: String,
    pub body: String,
    /// HTML-версия (оформленное письмо). Текст `body` уходит рядом как
    /// альтернатива для клиентов без HTML.
    pub html: Option<String>,
    pub in_reply_to: Option<String>,
    pub references: Option<String>,
    pub attachments: Vec<OutgoingAttachment>,
    /// Запросить уведомление о прочтении (Disposition-Notification-To: отправитель).
    pub read_receipt: bool,
    /// Служебные заголовки (например, время отложенной отправки).
    pub extra_headers: Vec<(String, String)>,
}

fn parse_mailbox(raw: &str) -> Result<Mailbox> {
    let text = raw.trim();
    // Разбираем «Имя <адрес>» сами: строгий разбор lettre спотыкается о круглые скобки,
    // точки и другие допустимые символы в отображаемом имени — например,
    // «Имя Отчество (Приёмная) <user@example.ru>» считалось некорректным адресом.
    let (name, address) = match (text.find('<'), text.rfind('>')) {
        (Some(open), Some(close)) if close > open + 1 => {
            let name = text[..open].trim().trim_matches('"').trim();
            (Some(name.to_string()).filter(|n| !n.is_empty()), text[open + 1..close].trim())
        }
        _ => (None, text),
    };
    let email = address
        .parse::<lettre::Address>()
        .map_err(|_| AppError::Other(format!("Некорректный адрес: «{raw}»")))?;
    Ok(Mailbox::new(name, email))
}

/// Разбивает строку адресов «a@b.ru, Имя <c@d.ru>; e@f.ru».
pub fn split_addresses(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_angle = false;
    let mut in_quotes = false;
    // Скобки в отображаемом имени — комментарий RFC 5322; запятая внутри них
    // не разделяет адресатов («Имя (приёмная, каб. 5) <a@b.ru>»).
    let mut parens = 0usize;
    for ch in raw.chars() {
        match ch {
            '(' if !in_quotes && !in_angle => {
                parens += 1;
                cur.push(ch);
            }
            ')' if !in_quotes && !in_angle && parens > 0 => {
                parens -= 1;
                cur.push(ch);
            }
            '"' => {
                in_quotes = !in_quotes;
                cur.push(ch);
            }
            '<' if !in_quotes => {
                in_angle = true;
                cur.push(ch);
            }
            '>' if !in_quotes => {
                in_angle = false;
                cur.push(ch);
            }
            ',' | ';' if !in_angle && !in_quotes && parens == 0 => {
                if !cur.trim().is_empty() {
                    out.push(cur.trim().to_string());
                }
                cur.clear();
            }
            _ => cur.push(ch),
        }
    }
    if !cur.trim().is_empty() {
        out.push(cur.trim().to_string());
    }
    out
}

/// Message-ID и References из заголовков — только безопасные символы.
fn clean_header_value(v: &str) -> Option<String> {
    let v: String = v.chars().filter(|c| !c.is_control()).collect();
    let v = v.trim().to_string();
    (!v.is_empty()).then_some(v)
}

/// Убрать картинки, которых нет внутри письма: `<img src="https://…">` из вставленного
/// чужого HTML или из `data:`-ссылки. Оставляем только встроенные `cid:` — у них есть
/// соответствующая часть письма. Так получатель не увидит битую картинку, а письмо
/// не потянет чужой сервер (трекер) при открытии.
fn strip_foreign_images(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    loop {
        let lower = rest.to_ascii_lowercase();
        let Some(start) = lower.find("<img") else {
            out.push_str(rest);
            return out;
        };
        out.push_str(&rest[..start]);
        let tag_start = &rest[start..];
        let end = tag_start.find('>').map(|i| i + 1).unwrap_or(tag_start.len());
        let tag = &tag_start[..end];
        let inner = tag.to_ascii_lowercase();
        let cid = inner.contains("src=\"cid:") || inner.contains("src='cid:") || inner.contains("src=cid:");
        if cid {
            out.push_str(tag);
        }
        rest = &tag_start[end..];
    }
}

/// Чистит HTML из редактора: только оформление текста, без скриптов,
/// обработчиков, форм и внешних картинок. Картинки допускаются только встроенные —
/// с адресом `cid:` и соответствующей частью письма (multipart/related).
pub fn sanitize_html(html: &str) -> String {
    use std::collections::HashSet;
    use std::borrow::Cow;
    let tags: HashSet<&str> = [
        "a", "b", "strong", "i", "em", "u", "s", "strike", "del", "sub", "sup", "br", "p", "div", "span", "font",
        "blockquote", "ul", "ol", "li", "h1", "h2", "h3", "h4", "pre", "code", "hr", "table", "thead", "tbody",
        "tr", "td", "th", "img",
    ]
    .into_iter()
    .collect();
    let generic: HashSet<&str> = ["style", "align", "dir"].into_iter().collect();
    let mut b = ammonia::Builder::default();
    b.tags(tags)
        .generic_attributes(generic)
        .add_tag_attributes("font", &["face", "size", "color"])
        .add_tag_attributes("a", &["href", "title"])
        .add_tag_attributes("img", &["src", "alt", "width", "height", "title"])
        .add_tag_attributes("td", &["colspan", "rowspan"])
        .add_tag_attributes("th", &["colspan", "rowspan"])
        .url_schemes(["http", "https", "mailto", "tel", "cid"].into_iter().collect())
        // `cid` разрешён общей схемой, но нужен только встроенным картинкам:
        // внешняя картинка (http, data) в письме — это трекер или чужой запрос из
        // программы получателя, поэтому у `img` остаётся лишь `cid:`.
        .attribute_filter(|element, attribute, value| match (element, attribute) {
            ("img", "src") if !value.to_ascii_lowercase().starts_with("cid:") => None,
            _ => Some(Cow::Borrowed(value)),
        })
        .link_rel(Some("noopener noreferrer"));
    b.clean(&strip_foreign_images(html)).to_string()
}

/// Обёртка письма: кодировка и базовый шрифт, как в веб-клиентах.
pub fn html_document(fragment: &str) -> String {
    format!(
        "<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\"></head>\n<body><div style=\"font-family: Arial, Helvetica, sans-serif; font-size: 14px; line-height: 1.4;\">{}</div></body></html>\n",
        sanitize_html(fragment)
    )
}

pub fn build(msg: Outgoing) -> Result<Message> {
    if msg.to.is_empty() && msg.cc.is_empty() && msg.bcc.is_empty() {
        return Err(AppError::Other("Укажите хотя бы одного получателя".into()));
    }
    let from = Mailbox::new(
        msg.from_name.filter(|n| !n.trim().is_empty()),
        msg.from_address
            .parse()
            .map_err(|_| AppError::Other(format!("Некорректный адрес отправителя: {}", msg.from_address)))?,
    );

    let mut builder = Message::builder()
        .from(from)
        .subject(msg.subject)
        .date_now()
        .user_agent(format!("Atom Workspace {}", env!("CARGO_PKG_VERSION")));
    for to in &msg.to {
        builder = builder.to(parse_mailbox(to)?);
    }
    for cc in &msg.cc {
        builder = builder.cc(parse_mailbox(cc)?);
    }
    for bcc in &msg.bcc {
        builder = builder.bcc(parse_mailbox(bcc)?);
    }
    // Исходник хранит Bcc для черновиков и очереди; на провод его убирает
    // send_raw, а EWS передаёт скрытых адресатов отдельным BccRecipients.
    builder = builder.keep_bcc();
    if let Some(id) = msg.in_reply_to.as_deref().and_then(clean_header_value) {
        builder = builder.in_reply_to(id);
    }
    if let Some(refs) = msg.references.as_deref().and_then(clean_header_value) {
        builder = builder.references(refs);
    }
    if msg.read_receipt {
        builder = builder.raw_header(HeaderValue::new(HeaderName::new_from_ascii_str("Disposition-Notification-To"), format!("<{}>", msg.from_address.trim())));
    }
    for (name, value) in msg.extra_headers {
        let name = HeaderName::new_from_ascii(name).map_err(|_| AppError::Other("Некорректный заголовок".into()))?;
        if let Some(v) = clean_header_value(&value) {
            builder = builder.raw_header(HeaderValue::new(name, v));
        }
    }

    let text = SinglePart::plain(msg.body.replace("\r\n", "\n"));
    let html = msg.html.filter(|h| !h.trim().is_empty()).map(|h| SinglePart::html(html_document(&h)));
    let ct_of = |raw: &str| ContentType::parse(raw).unwrap_or_else(|_| ContentType::parse("application/octet-stream").expect("valid"));
    // Встроенные картинки (cid) идут рядом с HTML; остальное — обычные вложения.
    let mut inline = Vec::new();
    let mut files = Vec::new();
    for a in msg.attachments {
        if let Some(cid) = a.content_id {
            inline.push(Attachment::new_inline_with_name(cid, a.name).body(a.data, ct_of(&a.content_type)));
        } else {
            files.push(Attachment::new(a.name).body(a.data, ct_of(&a.content_type)));
        }
    }
    let message = match (html, inline.is_empty(), files.is_empty()) {
        (None, _, true) => builder.singlepart(text),
        (Some(html), true, true) => builder.multipart(MultiPart::alternative().singlepart(text).singlepart(html)),
        // Картинка в тексте: multipart/related внутри alternative, как в Outlook.
        (Some(html), false, no_files) => {
            let mut related = MultiPart::related().singlepart(html);
            for part in inline {
                related = related.singlepart(part);
            }
            let alternative = MultiPart::alternative().singlepart(text).multipart(related);
            if no_files {
                builder.multipart(alternative)
            } else {
                let mut mixed = MultiPart::mixed().multipart(alternative);
                for f in files {
                    mixed = mixed.singlepart(f);
                }
                builder.multipart(mixed)
            }
        }
        // HTML без встроенных картинок, но с обычными вложениями.
        (Some(html), true, false) => {
            let mut mixed = MultiPart::mixed().multipart(MultiPart::alternative().singlepart(text).singlepart(html));
            for f in files {
                mixed = mixed.singlepart(f);
            }
            builder.multipart(mixed)
        }
        (None, _, false) => {
            let mut mixed = MultiPart::mixed().singlepart(text);
            for f in files {
                mixed = mixed.singlepart(f);
            }
            builder.multipart(mixed)
        }
    };
    message.map_err(|e| AppError::Other(format!("Не удалось сформировать письмо: {e}")))
}

fn transport(host: &str, port: u16, user: &str, pass: &str) -> Result<AsyncSmtpTransport<Tokio1Executor>> {
    use lettre::transport::smtp::client::Tls;
    let creds = Credentials::new(user.to_string(), pass.to_string());
    // 465 — SMTPS (TLS сразу, Wrapper), иначе STARTTLS (Required, обычно 587). Корни —
    // системные и вшитые (tls.rs): внутренний УЦ работает без установки в ОС.
    let tls = if port == 465 { Tls::Wrapper(crate::tls::smtp_tls(host)?) } else { Tls::Required(crate::tls::smtp_tls(host)?) };
    Ok(AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(host)
        .port(port)
        .tls(tls)
        .credentials(creds)
        .timeout(Some(Duration::from_secs(60)))
        .build())
}

fn smtp_error(host: &str, port: u16, e: lettre::transport::smtp::Error) -> AppError {
    let text = e.to_string();
    if e.is_permanent() && (text.contains("535") || text.to_lowercase().contains("auth")) {
        AppError::Other("SMTP: сервер отклонил логин или пароль".into())
    } else if e.is_permanent() {
        AppError::Other(format!("SMTP-сервер отказал в отправке: {text}"))
    } else {
        AppError::Other(format!("SMTP-сервер {host}:{port} недоступен или ответил ошибкой: {text}"))
    }
}

pub async fn send(host: &str, port: u16, user: &str, pass: &str, message: &Message) -> Result<()> {
    transport(host, port, user, pass)?
        .send(message.clone())
        .await
        .map(|_| ())
        .map_err(|e| smtp_error(host, port, e))
}

/// Получатели конверта SMTP: To, Cc и Bcc; отправитель — From.
fn raw_envelope_parts(raw: &[u8]) -> Result<(Option<lettre::Address>, Vec<lettre::Address>)> {
    let msg = mail_parser::MessageParser::default()
        .parse_headers(raw)
        .ok_or_else(|| AppError::Other("Не удалось разобрать письмо".into()))?;
    let addr = |a: &mail_parser::Addr<'_>| a.address().and_then(|s| s.parse::<lettre::Address>().ok());
    let from = msg.from().and_then(|f| f.first()).and_then(addr);
    let mut to: Vec<lettre::Address> = Vec::new();
    for list in [msg.to(), msg.cc(), msg.bcc()].into_iter().flatten() {
        to.extend(list.iter().filter_map(addr));
    }
    if to.is_empty() {
        return Err(AppError::Other("В письме нет получателей".into()));
    }
    Ok((from, to))
}

/// Отправка готового исходника (отложенное письмо, уведомление о прочтении):
/// получатели — из заголовков To, Cc и Bcc, отправитель — From. Заголовок Bcc
/// в передаваемое письмо не попадает.
pub async fn send_raw(host: &str, port: u16, user: &str, pass: &str, raw: &[u8]) -> Result<()> {
    let (from, to) = raw_envelope_parts(raw)?;
    let wire = strip_header(raw, "bcc");
    let envelope = lettre::address::Envelope::new(from, to).map_err(|e| AppError::Other(format!("Конверт письма: {e}")))?;
    let transport = transport(host, port, user, pass)?;
    // Сначала проверка связи и входа: если сервер недоступен, письмо точно не ушло
    // и его можно отправить позже.
    match transport.test_connection().await {
        Ok(true) => {}
        Ok(false) => return Err(AppError::Unreachable(format!("SMTP {host}:{port}"), "не ответил".into())),
        // Сервер ответил отказом (например, на вход) — это не «нет сети».
        Err(e) if e.is_permanent() || e.is_transient() => return Err(smtp_error(host, port, e)),
        Err(e) => return Err(AppError::Unreachable(format!("SMTP {host}:{port}"), e.to_string())),
    }
    transport.send_raw(&envelope, &wire).await.map(|_| ()).map_err(|e| {
        if definitely_not_sent(&e) {
            smtp_error(host, port, e)
        } else {
            AppError::DeliveryUnknown(e.to_string())
        }
    })
}

/// Сервер ответил отказом (код 4xx/5xx) — письмо точно не принято. Обрыв связи,
/// таймаут и ошибки TLS во время передачи — результат неизвестен.
fn definitely_not_sent(e: &lettre::transport::smtp::Error) -> bool {
    e.is_permanent() || e.is_transient()
}

/// Убрать служебный заголовок и поставить текущую дату (отправка отложенного письма).
pub fn finalize_scheduled(raw: &[u8], header: &str) -> Vec<u8> {
    let mut bytes = format!("Date: {}\r\n", chrono::Utc::now().to_rfc2822()).into_bytes();
    bytes.extend_from_slice(&remove_headers(raw, &[header, "date"]));
    bytes
}

/// Убрать служебный заголовок (письмо снова обычный черновик).
pub fn strip_header(raw: &[u8], header: &str) -> Vec<u8> {
    remove_headers(raw, &[header])
}

fn remove_headers(raw: &[u8], names: &[&str]) -> Vec<u8> {
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n").map(|p| p + 2).unwrap_or(raw.len());
    let (head, body) = raw.split_at(split);
    let head = String::from_utf8_lossy(head);
    let mut out = String::new();
    let mut skip = false;
    let prefixes: Vec<String> = names.iter().map(|n| format!("{}:", n.to_ascii_lowercase())).collect();
    for line in head.split_inclusive("\r\n") {
        let continuation = line.starts_with(' ') || line.starts_with('\t');
        if !continuation {
            let l = line.to_ascii_lowercase();
            skip = prefixes.iter().any(|p| l.starts_with(p.as_str()));
        }
        if !skip {
            out.push_str(line);
        }
    }
    let mut bytes = out.into_bytes();
    bytes.extend_from_slice(body);
    bytes
}

/// Уведомление о прочтении (RFC 8098): multipart/report с машиночитаемой частью.
pub fn build_mdn(from_name: &str, from: &str, to: &str, original_subject: &str, original_id: Option<&str>) -> Vec<u8> {
    use base64::Engine as _;
    let enc = |s: &str| format!("=?utf-8?b?{}?=", base64::engine::general_purpose::STANDARD.encode(s.as_bytes()));
    let boundary = format!("mdn-{}", uuid::Uuid::new_v4().simple());
    let date = chrono::Utc::now().to_rfc2822();
    let from_hdr = if from_name.trim().is_empty() { format!("<{from}>") } else { format!("{} <{from}>", enc(from_name.trim())) };
    let text = format!("Ваше письмо «{original_subject}» прочитано {}.", chrono::Local::now().format("%d.%m.%Y в %H:%M"));
    let mut raw = String::new();
    raw.push_str(&format!("Date: {date}\r\nFrom: {from_hdr}\r\nTo: <{to}>\r\nSubject: {}\r\n", enc(&format!("Прочитано: {original_subject}"))));
    raw.push_str(&format!("Message-ID: <{}@atom-mail>\r\nMIME-Version: 1.0\r\n", uuid::Uuid::new_v4()));
    if let Some(id) = original_id.and_then(clean_header_value) {
        raw.push_str(&format!("References: {id}\r\nIn-Reply-To: {id}\r\n"));
    }
    raw.push_str(&format!("Content-Type: multipart/report; report-type=disposition-notification; boundary=\"{boundary}\"\r\n\r\n"));
    raw.push_str(&format!("--{boundary}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: base64\r\n\r\n{}\r\n", base64::engine::general_purpose::STANDARD.encode(text.as_bytes())));
    raw.push_str(&format!("--{boundary}\r\nContent-Type: message/disposition-notification\r\n\r\nReporting-UA: Atom Workspace {}\r\nFinal-Recipient: rfc822;{from}\r\n", env!("CARGO_PKG_VERSION")));
    if let Some(id) = original_id.and_then(clean_header_value) {
        raw.push_str(&format!("Original-Message-ID: {id}\r\n"));
    }
    raw.push_str(&format!("Disposition: manual-action/MDN-sent-manually; displayed\r\n\r\n--{boundary}--\r\n"));
    raw.into_bytes()
}

/// Проверка подключения (TLS + EHLO) — для диагностики.
pub async fn check(host: &str, port: u16, user: &str, pass: &str) -> std::result::Result<bool, String> {
    transport(host, port, user, pass)
        .map_err(|e| e.to_string())?
        .test_connection()
        .await
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_address_lists() {
        assert_eq!(
            split_addresses("a@b.ru, \"Иванов, Иван\" <ivanov@inst.test>; c@d.ru ,"),
            vec!["a@b.ru", "\"Иванов, Иван\" <ivanov@inst.test>", "c@d.ru"]
        );
    }

    #[test]
    fn comma_inside_comment_does_not_split_recipients() {
        assert_eq!(
            split_addresses("Имя (приёмная, каб. 5) <user@example.ru>, second@example.ru"),
            vec!["Имя (приёмная, каб. 5) <user@example.ru>", "second@example.ru"]
        );
    }

    #[test]
    fn accepts_parentheses_and_dots_in_display_name() {
        let m = parse_mailbox("Имя Отчество (Приёмная) <user@example.ru>").expect("адрес должен разбираться");
        assert_eq!(m.name.as_deref(), Some("Имя Отчество (Приёмная)"));
        assert_eq!(format!("{}", m.email), "user@example.ru");
    }

    #[test]
    fn accepts_quoted_display_name_with_comma() {
        let m = parse_mailbox("\"Имя, Отчество\" <user@example.ru>").expect("адрес должен разбираться");
        assert_eq!(m.name.as_deref(), Some("Имя, Отчество"));
        assert_eq!(format!("{}", m.email), "user@example.ru");
    }

    #[test]
    fn plain_address_has_no_name() {
        let m = parse_mailbox("user@example.ru").expect("адрес должен разбираться");
        assert_eq!(m.name, None);
        assert_eq!(format!("{}", m.email), "user@example.ru");
    }

    #[test]
    fn encoded_header_keeps_display_name_intact() {
        // Имя с скобками должно уходить закодированным словом (RFC 2047): тогда скобки
        // не читаются как комментарий, а получатель видит имя как есть.
        use base64::Engine as _;
        let out = |to: &str| Outgoing {
            from_name: None,
            from_address: "me@inst.test".into(),
            to: vec![to.into()],
            cc: vec![],
            bcc: vec![],
            subject: "Тема".into(),
            body: "Текст".into(),
            html: None,
            in_reply_to: None,
            references: None,
            read_receipt: false,
            extra_headers: vec![],
            attachments: vec![],
        };
        let decode = |text: &str| -> String {
            let line = text.lines().find(|l| l.starts_with("To: ")).expect("To");
            let word = line["To: ".len()..].split_whitespace().next().expect("слово");
            let b64 = word.trim_start_matches("=?utf-8?b?").trim_end_matches("?=");
            let bytes = base64::engine::general_purpose::STANDARD.decode(b64).expect("base64");
            String::from_utf8(bytes).expect("utf8")
        };
        for name in ["Reception (desk)", "Имя (Приёмная)"] {
            let msg = build(out(&format!("{name} <user@example.ru>"))).expect("сборка");
            let text = String::from_utf8_lossy(&msg.formatted()).to_string();
            assert_eq!(decode(&text), name, "{text}");
        }
    }

    #[test]
    fn broken_address_is_still_rejected() {
        assert!(parse_mailbox("Имя <не-адрес>").is_err());
        assert!(parse_mailbox("").is_err());
    }

    #[test]
    fn sanitizes_outgoing_html() {
        let clean = sanitize_html(r##"<p style="font-family: Georgia" onclick="x()"><b>Жирный</b> <font face="Courier New" size="5" color="#ff0000">шрифт</font></p><script>alert(1)</script><img src="https://t/x.png"><a href="javascript:alert(1)">a</a><a href="https://inst.test">b</a><iframe src="https://x"></iframe>"##);
        assert!(clean.contains(r#"<p style="font-family: Georgia"><b>Жирный</b>"#), "{clean}");
        assert!(clean.contains(r##"<font face="Courier New" size="5" color="#ff0000">"##), "{clean}");
        assert!(!clean.contains("onclick") && !clean.contains("script") && !clean.contains("<img") && !clean.contains("iframe"), "{clean}");
        assert!(!clean.contains("javascript") && clean.contains(r#"href="https://inst.test""#), "{clean}");
        assert!(html_document("<b>x</b>").contains("<meta charset=\"utf-8\">"));
    }

    #[test]
    fn embeds_inline_image_as_related_part() {
        let msg = build(Outgoing {
            from_name: None,
            from_address: "me@inst.test".into(),
            to: vec!["you@inst.test".into()],
            cc: vec![],
            bcc: vec![],
            subject: "С картинкой".into(),
            body: "Смотрите схему".into(),
            html: Some(r#"<p>Смотрите схему <img src="cid:img1" alt="схема"><img src="https://track/x.png"></p>"#.into()),
            in_reply_to: None,
            references: None,
            read_receipt: false,
            extra_headers: vec![],
            attachments: vec![
                OutgoingAttachment {
                    name: "схема.png".into(),
                    content_type: "image/png".into(),
                    data: vec![0x89, b'P', b'N', b'G'],
                    content_id: Some("img1".into()),
                },
                OutgoingAttachment {
                    name: "Отчёт.txt".into(),
                    content_type: "text/plain".into(),
                    data: b"data".to_vec(),
                    content_id: None,
                },
            ],
        })
        .expect("message");
        let raw = String::from_utf8(msg.formatted()).expect("utf8");
        assert!(raw.contains("multipart/related"), "{raw}");
        assert!(raw.contains("Content-ID: <img1>"), "{raw}");
        assert!(raw.contains("Content-Disposition: inline"), "{raw}");
        // Обычное вложение — отдельно от related, в mixed.
        assert!(raw.contains("multipart/mixed") && raw.contains("Content-Disposition: attachment"), "{raw}");
    }

    #[test]
    fn keeps_only_embedded_images_in_html() {
        let clean = sanitize_html(r#"<p>схема <img src="cid:img1" alt="схема"></p><p><img src="https://track/x.png"></p><p><img src="data:image/png;base64,AAA"></p>"#);
        assert!(clean.contains(r#"src="cid:img1""#), "встроенная картинка должна остаться: {clean}");
        assert!(!clean.contains("track/x.png"), "внешняя картинка не должна остаться: {clean}");
        assert!(!clean.contains("data:image"), "data:-картинка не должна остаться: {clean}");
        assert_eq!(clean.matches("<img").count(), 1, "{clean}");
    }

    #[test]
    fn builds_reply_with_attachment() {
        let msg = build(Outgoing {
            from_name: Some("Юшков Дмитрий".into()),
            from_address: "yushkov_do@inst.test".into(),
            to: vec!["Коллега <colleague@inst.test>".into()],
            cc: vec![],
            bcc: vec![],
            subject: "Re: Отчёт".into(),
            body: "Спасибо!\nДмитрий".into(),
            html: Some("<p><b>Спасибо!</b></p><p style=\"color: red\" onclick=\"x()\">Дмитрий</p><script>alert(1)</script><img src=\"https://track/x.png\">".into()),
            in_reply_to: Some("<abc@inst.test>".into()),
            references: Some("<root@inst.test> <abc@inst.test>".into()),
            read_receipt: true,
            extra_headers: vec![("X-Atom-Send-At".into(), "2030-01-01T09:00:00+03:00".into())],
            attachments: vec![OutgoingAttachment {
                name: "Отчёт.txt".into(),
                content_type: "text/plain".into(),
                data: "данные".as_bytes().to_vec(),
                content_id: None,
            }],
        })
        .expect("message");
        let raw = String::from_utf8(msg.formatted()).expect("utf8");
        assert!(raw.contains("In-Reply-To: <abc@inst.test>"));
        assert!(raw.contains("References: <root@inst.test> <abc@inst.test>"));
        assert!(raw.contains("multipart/mixed") && raw.contains("multipart/alternative") && raw.contains("text/html"));
        assert!(raw.contains("=?utf-8?b?"), "non-ASCII headers must be encoded");
        assert!(raw.contains("Disposition-Notification-To: <yushkov_do@inst.test>"), "{raw}");
        assert!(raw.contains("X-Atom-Send-At: 2030-01-01T09:00:00+03:00"));
        let fin = String::from_utf8(finalize_scheduled(raw.as_bytes(), "X-Atom-Send-At")).unwrap();
        assert!(!fin.contains("X-Atom-Send-At") && fin.starts_with("Date: ") && fin.matches("\nDate: ").count() == 0, "{}", &fin[..300]);
        assert!(fin.contains("Disposition-Notification-To") && fin.ends_with(raw.split_once("\r\n\r\n").unwrap().1));
        let mdn = String::from_utf8(build_mdn("Тест", "me@inst.test", "you@inst.test", "Отчёт", Some("<abc@inst.test>"))).unwrap();
        assert!(mdn.contains("report-type=disposition-notification") && mdn.contains("Original-Message-ID: <abc@inst.test>") && mdn.contains("Disposition: manual-action/MDN-sent-manually; displayed"));
        assert!(build(Outgoing {
            from_name: None,
            from_address: "a@b.ru".into(),
            to: vec!["не адрес".into()],
            cc: vec![],
            bcc: vec![],
            subject: String::new(),
            body: String::new(),
            html: None,
            in_reply_to: None,
            references: None,
            attachments: vec![],
            read_receipt: false,
            extra_headers: vec![],
        })
        .is_err());
    }

    #[test]
    fn bcc_reaches_envelope_but_not_wire_headers() {
        let message = build(Outgoing {
            from_name: None,
            from_address: "me@inst.test".into(),
            to: vec!["to@inst.test".into()],
            cc: vec!["cc@inst.test".into()],
            bcc: vec!["hidden@inst.test".into()],
            subject: "Bcc".into(),
            body: "Текст".into(),
            html: None,
            in_reply_to: None,
            references: None,
            attachments: vec![],
            read_receipt: false,
            extra_headers: vec![],
        })
        .expect("message");
        let raw = message.formatted();
        assert!(String::from_utf8_lossy(&raw).to_ascii_lowercase().contains("\r\nbcc:"));
        let (_, recipients) = raw_envelope_parts(&raw).expect("envelope");
        assert!(recipients.iter().any(|a| a.to_string() == "hidden@inst.test"));
        let wire = strip_header(&raw, "bcc");
        assert!(!String::from_utf8_lossy(&wire).to_ascii_lowercase().contains("\r\nbcc:"));
    }
}
