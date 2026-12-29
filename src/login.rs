//! Entering an account: by the QR code, in the browser, the terminal or an AI's chat, or by a code typed on the phone.

use crate::{Answer, App, Pairing, bad, now};
use qrcode::{QrCode, render::{svg, unicode::Dense1x2}};
use serde_json::json;
use std::sync::Arc;
use std::time::Duration;
use whatsapp_rust::pair_code::PairCodeOptions;

/// How long WhatsApp takes the code typed on the phone.
const TYPED: i64 = 170;

pub fn svg(code: &str) -> Option<String> {
    Some(QrCode::new(code).ok()?.render::<svg::Color>().min_dimensions(280, 280).build())
}

/// For a terminal: the light parts are drawn, so that it is read on a dark one.
pub fn blocks(code: &str) -> Option<String> {
    Some(QrCode::new(code).ok()?.render::<Dense1x2>().dark_color(Dense1x2::Light).light_color(Dense1x2::Dark).build())
}

pub fn png(code: &str) -> Option<Vec<u8>> {
    /// The side of each square, and the white edge in squares.
    const SIDE: u32 = 6;
    const EDGE: u32 = 4;
    let qr = QrCode::new(code).ok()?;
    let (width, colors) = (qr.width() as u32, qr.to_colors());
    let whole = (width + 2 * EDGE) * SIDE;
    let picture = image::GrayImage::from_fn(whole, whole, |x, y| {
        let (x, y) = ((x / SIDE).wrapping_sub(EDGE), (y / SIDE).wrapping_sub(EDGE));
        let dark = x < width && y < width && colors[(y * width + x) as usize] == qrcode::Color::Dark;
        image::Luma([if dark { 0 } else { 255 }])
    });
    let mut made = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut made, image::ImageFormat::Png).ok()?;
    Some(made.into_inner())
}

/// Only digits, with the country. None when it cannot be a number.
fn number(text: &str) -> Option<String> {
    let digits: String = text.chars().filter(char::is_ascii_digit).collect();
    let good = (8..=15).contains(&digits.len()) && !digits.starts_with('0') && text.chars().all(|c| c.is_ascii_digit() || "+-(). ".contains(c));
    good.then_some(digits)
}

/// Starts entering, or goes on with it, and answers when there is something to show.
pub async fn begin(app: &Arc<App>, phone: Option<&str>) -> Answer {
    let phone = phone.map(|p| number(p).ok_or_else(|| bad("Número inválido: use o código do país e o DDD, como 5511999990000"))).transpose()?;
    {
        let mut state = app.state();
        if state.status == "online" || state.entering {
            drop(state);
            return Ok(app.status());
        }
        let typed = state.pairing.as_ref().filter(|p| p.until > now());
        if phone.is_some() && typed.map(|p| &p.phone) == phone.as_ref() {
            drop(state);
            return Ok(app.status());
        }
        // Another number takes a new connection: a second code on the same one confuses the phone.
        if matches!(state.status, "expired" | "logged_out") || phone.is_some() && typed.is_some() {
            (state.status, state.code, state.pairing, state.again) = ("offline", None, None, true);
            app.turn.notify_one();
        }
    }
    let mut client = None;
    // WhatsApp drops who waits long to enter, and the connection takes a moment to come back.
    for _ in 0..120 {
        {
            let state = app.state();
            if state.status == "online" || state.entering {
                break;
            }
            client = app.client().filter(|c| c.is_socket_connected() && !state.again && state.code.is_some());
        }
        if client.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    if let (Some(phone), Some(client)) = (phone, &client) {
        let options = PairCodeOptions { phone_number: phone.clone(), ..Default::default() };
        let code = client.pair_with_code(options).await.map_err(|e| {
            let text = format!("{e} {e:?}");
            if text.contains("RateOverlimit") || text.contains("rate-overlimit") {
                ("failed", "O WhatsApp recusou mais um código agora. Espere alguns minutos, ou entre pelo QR".into())
            } else {
                crate::failed(e)
            }
        })?;
        app.state().pairing = Some(Pairing { phone, code, until: now() + TYPED });
        app.tell(json!({"event": "status", "status": "pair"}));
    }
    let known = matches!(app.state().status, "online") || app.state().entering;
    if client.is_none() && !known {
        return Err(("offline", "O WhatsApp não respondeu. Confira a internet".into()));
    }
    Ok(app.status())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_the_code_and_reads_the_number() {
        let code = "2@abc,def,ghi,jkl";
        let drawn = png(code).unwrap();
        let picture = image::load_from_memory(&drawn).unwrap().to_luma8();
        assert_eq!((picture.get_pixel(0, 0)[0], picture.get_pixel(25, 25)[0]), (255, 0), "a white edge, and then the corner mark");
        assert!(svg(code).unwrap().contains("<svg") && blocks(code).unwrap().lines().count() > 10);
        assert_eq!(number("+55 (11) 99999-0000").as_deref(), Some("5511999990000"));
        assert!(number("011999990000").is_none() && number("ana").is_none() && number("123").is_none() && number("1234567890123456").is_none());
    }
}
