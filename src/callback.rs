//! The pasted answer of a sign-in, for a machine where the browser cannot reach back by itself.

/// Checks a pasted address against the sign-in that is waiting (its port is in `start`) and returns what to ask it for.
/// Anything else is refused, so this can never be used to make the app call some other address.
pub fn callback(start: &str, pasted: &str) -> Result<(u16, String), &'static str> {
    const NOT_IT: &str = "Paste the whole address that starts http://127.0.0.1";
    const NO_CODE: &str = "That address has no sign-in code. Copy the whole of it.";
    let text = pasted.trim().trim_matches(['"', '\'']);
    let rest = text.strip_prefix("http://127.0.0.1:").or_else(|| text.strip_prefix("http://localhost:")).ok_or(NOT_IT)?;
    let (port, path) = rest.split_at(rest.find('/').ok_or(NO_CODE)?);
    let port: u16 = port.parse().map_err(|_| NOT_IT)?;
    let waiting: u16 = start.split(['?', '&']).find_map(|p| p.strip_prefix("port=")).and_then(|p| p.parse().ok()).ok_or(NOT_IT)?;
    if port != waiting {
        return Err("That address is from an older attempt. Use the one from the link shown now.");
    }
    let safe = path.chars().all(|c| c.is_ascii_alphanumeric() || "/?=&_-.%".contains(c));
    if !safe || !(path.starts_with("/?code=") || path.starts_with("/?error=")) {
        return Err(NO_CODE);
    }
    Ok((port, path.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: &str = "https://accounts.example/app?port=44709";

    #[test]
    fn only_the_waiting_sign_in_s_own_address_is_accepted() {
        assert_eq!(callback(START, " \"http://127.0.0.1:44709/?code=Ab-c_1\" "), Ok((44709, "/?code=Ab-c_1".to_string())));
        for bad in ["http://127.0.0.1:1234/?code=x", "http://example.com:44709/?code=x", "http://127.0.0.1:44709/admin", "http://127.0.0.1:44709/?code=x HTTP/1.1", START] {
            assert!(callback(START, bad).is_err(), "{bad}");
        }
    }
}
