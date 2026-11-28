//! Test state machine (`docs/todos/phase-2-pairing.md` §2).

use super::*;

#[test]
fn host_happy_path() {
    use PairingState::*;
    let mut machine = StateMachine::new(Role::Host);
    for state in [
        InvitationReady,
        Handshaking,
        SasPending,
        Paired,
        Transferring,
        Paired,
        Closed,
    ] {
        machine.transition(state).unwrap();
        assert_eq!(machine.state(), state);
    }
}

#[test]
fn client_happy_path() {
    use PairingState::*;
    let mut machine = StateMachine::new(Role::Client);
    for state in [QrScanned, Connecting, Verifying, SasPending, Paired, Closed] {
        machine.transition(state).unwrap();
    }
}

#[test]
fn invalid_transition_is_an_error() {
    use PairingState::*;
    let mut machine = StateMachine::new(Role::Host);
    assert!(machine.transition(Paired).is_err());
    machine.transition(InvitationReady).unwrap();
    assert!(machine.transition(Paired).is_err());
}

#[test]
fn bad_hello_returns_to_waiting() {
    use PairingState::*;
    let mut machine = StateMachine::new(Role::Host);
    machine.transition(InvitationReady).unwrap();
    machine.transition(Handshaking).unwrap();
    machine.transition(InvitationReady).unwrap();
    assert_eq!(machine.state(), InvitationReady);
}

#[test]
fn client_fingerprint_failure_returns_to_scanned() {
    use PairingState::*;
    let mut machine = StateMachine::new(Role::Client);
    machine.transition(QrScanned).unwrap();
    machine.transition(Connecting).unwrap();
    machine.transition(Verifying).unwrap();
    machine.transition(QrScanned).unwrap();
    assert_eq!(machine.state(), QrScanned);
}

#[test]
fn three_sas_mismatches_cancel_session() {
    use PairingState::*;
    let mut machine = StateMachine::new(Role::Host);
    machine.transition(InvitationReady).unwrap();
    machine.transition(Handshaking).unwrap();
    machine.transition(SasPending).unwrap();
    assert!(!machine.record_sas_mismatch().unwrap());
    assert!(!machine.record_sas_mismatch().unwrap());
    assert!(machine.record_sas_mismatch().unwrap());
    assert_eq!(machine.state(), Cancelled);
}

#[test]
fn closed_is_terminal() {
    use PairingState::*;
    let mut machine = StateMachine::new(Role::Client);
    machine.transition(QrScanned).unwrap();
    assert!(machine.transition(Closed).is_err());
    machine.transition(Connecting).unwrap();
    machine.transition(Closed).unwrap();
    assert!(machine.transition(QrScanned).is_err());
}
