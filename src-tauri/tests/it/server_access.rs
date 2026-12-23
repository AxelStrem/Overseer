//! Who may ask this server for a document.
//!
//! One shared secret, checked the same way for a browser and for an agent. The tests that
//! matter are the refusals, and the one about starting up: a server reachable from beyond
//! this machine without a token would publish a personal record to whoever finds the port.

use crate::common::shared;
use overseer::server::{from_environment, is_switched_on, refuse_to_start, Access, KnownHosts};
use std::net::IpAddr;

const TOKEN: &str = "correct-horse-battery-staple";

fn loopback() -> IpAddr {
    "127.0.0.1".parse().unwrap()
}
fn everywhere() -> IpAddr {
    "0.0.0.0".parse().unwrap()
}

#[test]
fn without_a_token_anyone_may_ask() {
    let _shared = shared();
    let open = Access::unrestricted();
    assert!(open.permits(None, None));
    assert!(!open.is_restricted());
}

#[test]
fn with_a_token_the_token_is_required() {
    let _shared = shared();
    let access = Access::with_token(TOKEN);
    assert!(!access.permits(None, None), "an unauthenticated request was allowed");
    assert!(access.permits(Some(&format!("Bearer {}", TOKEN)), None));
    // A browser cannot set a header on a pasted link, so the cookie counts too.
    assert!(access.permits(None, Some(TOKEN)));
}

#[test]
fn a_wrong_token_is_refused_however_it_arrives() {
    let _shared = shared();
    let access = Access::with_token(TOKEN);
    for wrong in ["", "wrong", "correct-horse-battery-stapl", "correct-horse-battery-staplee"] {
        assert!(
            !access.permits(Some(&format!("Bearer {}", wrong)), None),
            "'{}' was accepted as the token",
            wrong
        );
        assert!(!access.permits(None, Some(wrong)), "'{}' was accepted as a cookie", wrong);
    }
}

#[test]
fn a_token_without_the_scheme_is_not_a_bearer_token() {
    let _shared = shared();
    let access = Access::with_token(TOKEN);
    assert!(
        !access.permits(Some(TOKEN), None),
        "a bare Authorization value was treated as a bearer token"
    );
}

#[test]
fn it_will_not_listen_beyond_this_machine_without_a_token() {
    let _shared = shared();
    assert!(
        refuse_to_start(&everywhere(), &Access::unrestricted(), false).is_some(),
        "an open server was allowed to listen on every interface"
    );
    assert!(
        refuse_to_start(&everywhere(), &Access::with_token(TOKEN), false).is_none(),
        "a server with a token was refused"
    );
    assert!(
        refuse_to_start(&loopback(), &Access::unrestricted(), false).is_none(),
        "a loopback server was refused, which would make the local workflow need a token"
    );
}

#[test]
fn asked_for_by_name_it_listens_beyond_this_machine_without_a_token() {
    let _shared = shared();
    assert!(
        refuse_to_start(&everywhere(), &Access::unrestricted(), true).is_none(),
        "--open did not let a server on a home network start without a token"
    );
    let refusal = refuse_to_start(&everywhere(), &Access::unrestricted(), false).unwrap();
    assert!(refusal.contains("--open"), "the refusal does not say how to serve open: {}", refusal);
}

#[test]
fn an_address_or_localhost_is_a_name_anyone_may_use() {
    let _shared = shared();
    let hosts = KnownHosts::default();
    for host in [
        "localhost", "localhost:4747", "LocalHost:80", "localhost.", "docs.localhost:4747",
        "127.0.0.1", "127.0.0.1:4747", "192.168.1.5:4747", "[::1]", "[::1]:4747",
    ] {
        assert!(hosts.expects(host), "'{}' was refused", host);
    }
    for host in [
        "", ":4747", "evil.example", "evil.example:4747", "localhost.evil.example",
        "127.0.0.1.evil.example", "notlocalhost", "[::1].evil.example", "[evil.example]",
        "[::1", "localhost:evil.example", "localhost:80:80", "localhost@evil.example",
    ] {
        assert!(!hosts.expects(host), "'{}' was accepted", host);
    }
}

#[test]
fn a_listed_name_is_known_whole_and_on_any_port() {
    let _shared = shared();
    let hosts = KnownHosts::listed(" Docs.Example, tower:4747,, ").unwrap();
    for host in ["docs.example", "DOCS.example:443", "docs.example.", "tower", "tower:80", "localhost"] {
        assert!(hosts.expects(host), "'{}' was refused", host);
    }
    for host in ["example", "my.docs.example", "docs.example.evil.example", "tower2"] {
        assert!(!hosts.expects(host), "'{}' was accepted", host);
    }
    for wrong in ["https://docs.example", "docs.example/overseer", "*.example"] {
        assert_eq!(KnownHosts::listed(&format!("tower,{}", wrong)).unwrap_err(), wrong);
    }
}

#[test]
fn a_setting_comes_from_the_first_variable_that_is_set() {
    let _shared = shared();
    let env = |name: &str| match name {
        "OVERSEER_PORT" => None,
        "BLANK" => Some("  ".to_string()),
        "PORT" => Some("8080".to_string()),
        _ => None,
    };
    assert_eq!(
        from_environment(&["OVERSEER_PORT", "BLANK", "PORT"], env),
        Some(("PORT", "8080".to_string())),
        "an unset or blank variable was not passed over"
    );
    assert_eq!(from_environment(&["OVERSEER_PORT"], env), None);
    let both = |name: &str| Some(format!("from {}", name));
    assert_eq!(
        from_environment(&["OVERSEER_PORT", "PORT"], both),
        Some(("OVERSEER_PORT", "from OVERSEER_PORT".to_string())),
        "the host's PORT won over the port Overseer was given"
    );
}

#[test]
fn a_switch_is_on_only_when_it_says_so() {
    let _shared = shared();
    for on in ["1", "true", "YES", " on "] {
        assert!(is_switched_on(on), "'{}' did not switch it on", on);
    }
    for off in ["0", "false", "no", "off", "", "maybe"] {
        assert!(!is_switched_on(off), "'{}' switched it on", off);
    }
}
