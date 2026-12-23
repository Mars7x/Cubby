//! Checks against Epic's real services, with no account: run with
//! `cargo test -p cubby-epic -- --ignored`.

/// A made-up code reaches Epic over HTTPS and comes back refused, as a
/// sign-in to do again.
#[test]
#[ignore = "reaches Epic over the network"]
fn a_made_up_code_is_refused() {
    let client = cubby_epic::Client::new();
    match client.sign_in("00000000000000000000000000000000") {
        Err(cubby_epic::Error::SignedOut(message)) => eprintln!("refused: {message}"),
        other => panic!("expected a refusal, got {other:?}"),
    }
}
