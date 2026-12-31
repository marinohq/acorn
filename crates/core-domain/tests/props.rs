//! Property tests: valid values survive a serde round-trip; parsing never panics.

use core_domain::{
    CustomEnvironment, Environment, Host, Hostname, ItemKind, ItemPayload, Label, Port,
    QuickConnect, Tag, Username,
};
use proptest::prelude::*;

fn host_strategy() -> impl Strategy<Value = Host> {
    (
        "[A-Za-z0-9 ]{1,40}",
        "[a-z0-9][a-z0-9.-]{0,60}",
        1u16..=u16::MAX,
        proptest::option::of("[a-z_][a-z0-9_]{0,15}"),
        proptest::collection::btree_set("[a-z0-9-]{1,12}", 0..4),
        prop_oneof![
            Just(Environment::None),
            Just(Environment::Dev),
            Just(Environment::Staging),
            Just(Environment::Prod),
            ("[a-z]{5,24}", "#[0-9a-f]{6}", any::<bool>()).prop_filter_map(
                "built-in name",
                |(n, c, p)| {
                    CustomEnvironment::new(&n, &c, p)
                        .ok()
                        .map(Environment::Custom)
                }
            )
        ],
    )
        .prop_filter_map(
            "label must be non-blank",
            |(label, host, port, user, tags, env)| {
                let mut h = Host::new(Label::new(label).ok()?, Hostname::new(host).ok()?);
                h.port = Port::new(port).ok()?;
                h.username = user.map(Username::new).transpose().ok()?;
                h.tags = tags
                    .into_iter()
                    .map(Tag::new)
                    .collect::<Result<_, _>>()
                    .ok()?;
                h.environment = env;
                Some(h)
            },
        )
}

proptest! {
    #[test]
    fn host_round_trips(h in host_strategy()) {
        let bytes = ItemPayload::Host(h.clone()).to_json().unwrap();
        match ItemPayload::from_json(ItemKind::Host, &bytes).unwrap() {
            ItemPayload::Host(back) => prop_assert_eq!(back, h),
            _ => prop_assert!(false, "wrong kind"),
        }
    }

    #[test]
    fn quick_connect_never_panics(s in "\\PC{0,80}") {
        let _ = QuickConnect::parse(&s);
    }

    #[test]
    fn payload_parse_never_panics(bytes in proptest::collection::vec(any::<u8>(), 0..256), k in 1u16..=4) {
        let _ = ItemPayload::from_json(ItemKind::try_from(k).unwrap(), &bytes);
    }
}
