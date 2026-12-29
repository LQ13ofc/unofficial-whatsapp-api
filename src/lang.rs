//! The messages for a person are written in Portuguese in the code. Who does not use the PC in Portuguese gets them in English.

/// Whole sentences first, and then the pieces of those made with a field name.
const ENGLISH: &[(&str, &str)] = &[
    ("Conversa inválida: use o id, ou o número com o código do país", "Invalid chat: use its id, or the phone number with the country code"),
    ("Conversa inválida", "Invalid chat"),
    ("Esta mensagem não está guardada", "This message is not kept here"),
    ("O conteúdo desta mensagem não está mais aqui", "The content of this message is no longer here"),
    ("A mensagem respondida não está guardada", "The message being replied to is not kept here"),
    ("Nenhum contato para ver o status", "No contact to see the status"),
    ("O WhatsApp já está conectado", "WhatsApp is already connected"),
    ("O WhatsApp não está conectado", "WhatsApp is not connected"),
    ("Ninguém entrou nesta conta: use login", "Nobody is logged in: use login"),
    ("Esta conversa não tem mensagens guardadas", "This chat has no messages kept here"),
    ("Nome de arquivo inválido", "Invalid file name"),
    ("\"data\" não é Base64", "\"data\" is not Base64"),
    ("O arquivo está vazio ou passa de 100 MB", "The file is empty or larger than 100 MB"),
    ("O arquivo passa de 100 MB", "The file is larger than 100 MB"),
    ("Faltam \"latitude\" e \"longitude\"", "Missing \"latitude\" and \"longitude\""),
    ("Esta enquete não pode mais ser votada daqui", "This poll can no longer be voted on from here"),
    ("Falta \"start\": a hora, em segundos", "Missing \"start\": the time, in seconds"),
    ("Este evento não pode mais ser respondido daqui", "This event can no longer be answered from here"),
    ("Falta \"when\": uma hora futura, em segundos", "Missing \"when\": a future time, in seconds"),
    ("Só se corrige um texto seu", "Only your own texts can be edited"),
    ("Não se sabe quem mandou", "It is not known who sent it"),
    ("Ajuste de privacidade desconhecido", "Unknown privacy setting"),
    ("Já há uma ligação", "There is already a call"),
    ("Ninguém está ligando", "Nobody is calling"),
    ("A ligação já é de vídeo", "The call already has video"),
    ("Nenhuma câmera", "No camera"),
    ("Nenhuma ligação aberta", "No open call"),
    ("Pedido desconhecido. {\"op\":\"help\"} lista todos", "Unknown operation. {\"op\":\"help\"} lists them all"),
    ("Pedido inválido: não é um objeto JSON", "Invalid request: not a JSON object"),
    ("Esta mensagem não tem arquivo", "This message has no file"),
    ("O celular não tem mais este arquivo", "The phone no longer has this file"),
    ("Este vídeo não é MP4 com H.264, o que os celulares abrem. Converta antes, ou instale o ffmpeg", "This video is not MP4 with H.264, which phones can play. Convert it first, or install ffmpeg"),
    ("O ffmpeg não conseguiu preparar este vídeo", "ffmpeg could not prepare this video"),
    ("Este áudio não abre", "This audio cannot be read"),
    ("Tipo de arquivo desconhecido", "Unknown kind of file"),
    ("Esta imagem não abre", "This picture cannot be read"),
    ("Este arquivo não existe", "This file does not exist"),
    ("A ligação de vídeo precisa do ffmpeg e do ffplay instalados", "Video calls need ffmpeg and ffplay installed"),
    ("O som deste PC não abriu", "The sound of this PC did not open"),
    ("Um programa isolado não manda no WhatsApp", "A sandboxed program may not command WhatsApp"),
    ("O WhatsApp não respondeu. Confira a internet", "WhatsApp did not answer. Check the internet connection"),
    ("O WhatsApp recusou mais um código agora. Espere alguns minutos, ou entre pelo QR", "WhatsApp refused another code for now. Wait a few minutes, or use the QR code"),
    ("Número inválido: use o código do país e o DDD, como 5511999990000", "Invalid number: include the country code, as in 14155550123"),
    ("Esta chave não vale", "This token is not valid"),
    ("Este endereço não existe", "This address does not exist"),
    (": true ou false", ": true or false"),
    (": uma lista de textos", ": a list of texts"),
    ("\" está vazio", "\" is empty"),
    ("Falta \"", "Missing \""),
    (" ou ", " or "),
];

/// Whether this PC is used in Portuguese.
pub fn portuguese() -> bool {
    static FOUND: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *FOUND.get_or_init(|| sys_locale::get_locale().is_some_and(|l| l.to_lowercase().starts_with("pt")))
}

/// What a request asked with `lang`, or the language of the PC.
pub fn wants_portuguese(ask: &serde_json::Value) -> bool {
    ask["lang"].as_str().map_or_else(portuguese, |l| l.to_lowercase().starts_with("pt"))
}

pub fn say(text: &str, portuguese: bool) -> String {
    if portuguese {
        return text.into();
    }
    if let Some((_, english)) = ENGLISH.iter().find(|(own, _)| *own == text) {
        return (*english).into();
    }
    // Only what this program made with a field name: an error of WhatsApp stays as it came.
    if text.contains("Falta \"") || text.ends_with("está vazio") || text.contains(": ") && text.contains(" ou ") {
        return ENGLISH[ENGLISH.len() - 5..].iter().fold(text.to_string(), |t, (own, english)| t.replace(own, english));
    }
    text.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_message_has_its_english() {
        for source in [include_str!("ops.rs"), include_str!("media.rs"), include_str!("main.rs"), include_str!("login.rs"), include_str!("http.rs"), include_str!("sound.rs"), include_str!("video.rs")] {
            let source = source.split("#[cfg(test)]").next().unwrap();
            for mark in ["bad(\"", "\", \"", "failed(\""] {
                for (at, _) in source.match_indices(mark) {
                    let rest = &source[at + mark.len()..];
                    let mut end = 0;
                    while !(rest[end..].starts_with('"') && !rest[..end].ends_with('\\')) {
                        end += rest[end..].chars().next().unwrap().len_utf8();
                    }
                    let text = rest[..end].replace("\\\"", "\"");
                    let before = &source[..at];
                    let code = ["(\"failed", "(\"not_found", "(\"busy", "(\"offline", "(\"forbidden", "(\"unauthorized"].iter().any(|c| before.ends_with(c));
                    if (mark != "\", \"" || code) && !text.is_ascii() {
                        let english = say(&text, false);
                        assert!(english != text && !english.contains(['ã', 'ç', 'é', 'ó', 'í']), "no English for: {text}");
                    }
                }
            }
        }
        assert_eq!(say("Falta \"on\": true ou false", false), "Missing \"on\": true or false");
        assert_eq!(say("state: composing, recording ou paused", false), "state: composing, recording or paused");
        assert_eq!(say("\"people\" está vazio", false), "\"people\" is empty");
    }
}
