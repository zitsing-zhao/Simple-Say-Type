//! Which microphone to open. Same rules as `micRouting.ts`: a chosen device is never replaced by
//! another one, and a virtual sound card that is the Windows default is skipped.
use crate::{commands::audio_mute::CaptureEndpoint, storage::Storage};

const LAST_GOOD: &str = "micLastGoodDevice";

#[derive(Debug, PartialEq)]
pub(super) struct Choice {
    /// `None`: let Windows decide.
    pub uid: Option<String>,
    pub skipped_virtual: bool,
}

pub(super) fn choose(
    selected: Option<String>,
    endpoints: &[(String, CaptureEndpoint)],
    last_good: &str,
) -> Choice {
    let default_is_virtual = endpoints.iter().any(|(_, e)| e.is_default && e.is_virtual);
    if selected.is_some() || !default_is_virtual {
        return Choice { uid: selected, skipped_virtual: false };
    }
    let real = || endpoints.iter().filter(|(uid, e)| !e.is_virtual && !uid.is_empty());
    let pick = real()
        .find(|(_, e)| !last_good.is_empty() && key(&e.name) == last_good)
        .or_else(|| real().find(|(_, e)| e.is_default_communications))
        .or_else(|| real().next());
    Choice { uid: pick.map(|(uid, _)| uid.clone()), skipped_virtual: pick.is_some() }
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
        let id = |uid: &str, skipped_virtual| Choice { uid: Some(uid.into()), skipped_virtual };
        let mut list =
            vec![endpoint("Cable", true, true, false), endpoint("Desk", false, false, false), endpoint("Head Set", false, false, true)];
        assert_eq!(choose(Some("gone".into()), &list, ""), id("gone", false));
        assert_eq!(choose(None, &list, "desk"), id("id-Desk", true));
        assert_eq!(choose(None, &list, "unplugged"), id("id-Head Set", true));
        list.truncate(2);
        assert_eq!(choose(None, &list, ""), id("id-Desk", true));
        list.truncate(1);
        assert_eq!(choose(None, &list, ""), Choice { uid: None, skipped_virtual: false });
        assert_eq!(choose(None, &[endpoint("Desk", false, true, true)], "x"), Choice { uid: None, skipped_virtual: false });
    }
}
