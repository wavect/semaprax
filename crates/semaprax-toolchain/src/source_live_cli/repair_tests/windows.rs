use super::*;

pub(super) fn assert_checkpoint_host_refusal() {
    let fixture = new_fixture();
    let checkpoint = fixture.join("checkpoint");
    for attempt in [
        CheckpointDir::fresh(&checkpoint, fixture.path()),
        CheckpointDir::existing(&checkpoint, fixture.path()),
    ] {
        let error = attempt.err().expect("Windows checkpoint host must refuse");
        assert_eq!(
            error.reason,
            "source-live CLI requires a Unix checkpoint host"
        );
        assert!(!checkpoint.exists());
    }
}

#[test]
fn checkpoint_host_refuses_fresh_and_resume_without_creating_state() {
    assert_checkpoint_host_refusal();
}
