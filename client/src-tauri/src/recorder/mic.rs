//! Which microphone to open. Same rules as `micRouting.ts`: a chosen device is never replaced by
//! another one, and a virtual sound card that is the Windows default is skipped.
use crate::{commands::audio_mute::CaptureEndpoint, storage::Storage};

const LAST_GOOD: &str = "micLastGoodDevice";

/// `None`: let Windows decide.
pub(super) fn choose(
    selected: Option<String>,
    endpoints: &[(String, CaptureEndpoint)],
    last_good: &str,
) -> Option<String> {
    let default_is_virtual = endpoints.iter().any(|(_, e)| e.is_default && e.is_virtual);
    if selected.is_some() || !default_is_virtual {
        return selected;
    }
    let real = || endpoints.iter().filter(|(uid, e)| !e.is_virtual && !uid.is_empty());
    real()
        .find(|(_, e)| !last_good.is_empty() && key(&e.name) == last_good)
        .or_else(|| real().find(|(_, e)| e.is_default_communications))
        .or_else(|| real().next())
        .map(|(uid, _)| uid.clone())
}

pub(super) fn last_good(db: &Storage) -> String {
    db.get(LAST_GOOD, None).as_str().unwrap_or("").trim().to_owned()
}

/// Speech was recognized from this microphone.
pub(super) fn remember(db: &Storage, name: &str, endpoints: &[(String, CaptureEndpoint)]) {
    let key = key(name);
    let real = endpoints.iter().any(|(_, e)| e.name == name && !e.is_virtual);
    if real && !key.is_empty() && last_good(db) != key {
        let _ = db.set(LAST_GOOD, &key.into());
    }
}

fn key(name: &str) -> String {
    name.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn endpoint(name: &str, is_virtual: bool, is_default: bool, comms: bool) -> (String, CaptureEndpoint) {
        let e = CaptureEndpoint {
            name: name.into(),
            enumerator: String::new(),
            is_virtual,
            is_default,
            is_default_communications: comms,
        };
        (format!("id-{name}"), e)
    }

    #[test]
    fn only_a_virtual_default_is_replaced() {
        let id = |uid: &str| Some(uid.to_owned());
        let mut list =
            vec![endpoint("Cable", true, true, false), endpoint("Desk", false, false, false), endpoint("Head Set", false, false, true)];
        assert_eq!(choose(Some("gone".into()), &list, ""), id("gone"));
        assert_eq!(choose(None, &list, "desk"), id("id-Desk"));
        assert_eq!(choose(None, &list, "unplugged"), id("id-Head Set"));
        list.truncate(2);
        assert_eq!(choose(None, &list, ""), id("id-Desk"));
        list.truncate(1);
        assert_eq!(choose(None, &list, ""), None);
        assert_eq!(choose(None, &[endpoint("Desk", false, true, true)], "x"), None);
    }
}
