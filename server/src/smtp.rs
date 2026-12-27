//! Минимальный SMTP-клиент (без TLS): только для отправки кода подтверждения.
//! Используется, когда заданы SMTP_HOST/SMTP_USER/SMTP_PASS/SMTP_FROM.

use base64::Engine;
use std::io::{Read, Write};
use std::net::TcpStream;

fn read_line(stream: &mut TcpStream) -> std::io::Result<String> {
    let mut buf = String::new();
    let mut byte = [0u8; 1];
    loop {
        stream.read_exact(&mut byte)?;
        let c = byte[0] as char;
        if c == '\n' {
            break;
        }
        buf.push(c);
    }
    Ok(buf.trim_end_matches('\r').to_string())
}

fn read_reply(stream: &mut TcpStream) -> std::io::Result<String> {
    loop {
        let line = read_line(stream)?;
        if !line.starts_with('-') {
            return Ok(line);
        }
    }
}

fn ok(reply: &str, expected: &str) -> Result<(), String> {
    let code = reply.split_whitespace().next().unwrap_or("");
    if code == expected {
        Ok(())
    } else {
        Err(format!("SMTP: ожидался {expected}, получено: {reply}"))
    }
}

pub fn send_email(
    cfg: &crate::state::Config,
    to: &str,
    subject: &str,
    body: &str,
) -> Result<(), String> {
    let host = cfg.smtp_host.as_deref().ok_or("SMTP_HOST не задан")?;
    let port = cfg.smtp_port;
    let mut stream = TcpStream::connect((host, port)).map_err(|e| format!("connect: {e}"))?;
    // Приветствие сервера.
    let greeting = read_reply(&mut stream).map_err(|e| format!("greeting: {e}"))?;
    if !greeting.starts_with("220") {
        return Err(format!("SMTP: неожиданное приветствие: {greeting}"));
    }
    // EHLO
    writeln!(stream, "EHLO vibegram").map_err(|e| format!("ehlo write: {e}"))?;
    stream.flush().map_err(|e| format!("ehlo flush: {e}"))?;
    let _ehlo = read_reply(&mut stream).map_err(|e| format!("ehlo reply: {e}"))?;
    // AUTH LOGIN
    if let (Some(user), Some(pass)) = (&cfg.smtp_user, &cfg.smtp_pass) {
        writeln!(stream, "AUTH LOGIN").map_err(|e| format!("auth write: {e}"))?;
        stream.flush().map_err(|e| format!("auth flush: {e}"))?;
        let mut r = read_reply(&mut stream).map_err(|e| format!("auth reply: {e}"))?;
        if !r.starts_with("334") {
            return Err(format!("SMTP: ожидался 334, получено: {r}"));
        }
        let cred = base64::engine::general_purpose::STANDARD.encode(user.as_bytes());
        writeln!(stream, "AUTHENTICATE LOGIN").map_err(|e| format!("auth2 write: {e}"))?;
        stream.flush().map_err(|e| format!("auth2 flush: {e}"))?;
        writeln!(stream, "{cred}").map_err(|e| format!("auth2 send: {e}"))?;
        stream.flush().map_err(|e| format!("auth2 flush: {e}"))?;
        r = read_reply(&mut stream).map_err(|e| format!("auth2 reply: {e}"))?;
        if !r.starts_with("334") {
            return Err(format!("SMTP: ожидался 334, получено: {r}"));
        }
        let cred = base64::engine::general_purpose::STANDARD.encode(pass.as_bytes());
        writeln!(stream, "{cred}").map_err(|e| format!("auth send: {e}"))?;
        stream.flush().map_err(|e| format!("auth flush: {e}"))?;
        let r = read_reply(&mut stream).map_err(|e| format!("auth reply: {e}"))?;
        ok(&r, "235")?;
    }
    // MAIL FROM
    let from = cfg
        .smtp_from
        .clone()
        .unwrap_or_else(|| "VibeGram <no-reply@vibegram.app>".into());
    writeln!(stream, "MAIL FROM:<{from}>").map_err(|e| format!("mail write: {e}"))?;
    stream.flush().map_err(|e| format!("mail flush: {e}"))?;
    ok(
        &read_reply(&mut stream).map_err(|e| format!("mail reply: {e}"))?,
        "250",
    )?;
    // RCPT TO
    writeln!(stream, "RCPT TO:<{to}>").map_err(|e| format!("rcpt write: {e}"))?;
    stream.flush().map_err(|e| format!("rcpt flush: {e}"))?;
    ok(
        &read_reply(&mut stream).map_err(|e| format!("rcpt reply: {e}"))?,
        "250",
    )?;
    // DATA
    writeln!(stream, "DATA").map_err(|e| format!("data write: {e}"))?;
    stream.flush().map_err(|e| format!("data flush: {e}"))?;
    let mut r = read_reply(&mut stream).map_err(|e| format!("data reply: {e}"))?;
    if !r.starts_with("354") {
        return Err(format!("SMTP: ожидался 354, получено: {r}"));
    }
    let msg = format!("From: {from}\r\nTo: {to}\r\nSubject: {subject}\r\n\r\n{body}\r\n.");
    stream
        .write_all(msg.as_bytes())
        .map_err(|e| format!("data write: {e}"))?;
    stream.flush().map_err(|e| format!("data flush: {e}"))?;
    r = read_reply(&mut stream).map_err(|e| format!("data reply: {e}"))?;
    ok(&r, "250")?;
    // QUIT
    writeln!(stream, "QUIT").map_err(|e| format!("quit write: {e}"))?;
    let _ = stream.flush();
    Ok(())
}
