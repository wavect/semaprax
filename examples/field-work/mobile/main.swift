// Test driver only. Every decision comes from the bindings generated from
// src/domain.spx. Identities, rows and HTTP statuses are synthetic.

func require(_ condition: Bool, _ message: String) {
    guard condition else { fatalError(message) }
}

func expectContractFailure(_ body: () throws -> Void) {
    do {
        try body()
        fatalError("expected contract failure")
    } catch let failure as SemapraxFailure {
        require(failure.domain == 1 && failure.code == 1, "unexpected failure \(failure)")
    } catch {
        fatalError("unexpected error: \(error)")
    }
}

// Worker 3, team 1, device 8 and assignment 7 throughout.
func capture(_ snapshot: Int64, _ outbox: Int64) throws -> Int64 {
    guard try Semaprax.snapshot_may_capture(snapshot, 7, 7, 1, 1) else { return outbox }
    return try Semaprax.outbox_capture(outbox)
}

do {
    var snapshot: Int64 = 0
    var outbox: Int64 = 0

    // An invalid count is refused and leaves the host's state unchanged.
    let tooMany = try Semaprax.snapshot_can_publish(snapshot, 33)
    require(!tooMany, "33 rows admitted")
    expectContractFailure { snapshot = try Semaprax.snapshot_publish(snapshot, 33) }
    require(snapshot == 0, "failed publication changed the snapshot")
    outbox = try capture(snapshot, outbox)
    require(outbox == 0, "capture before publication")

    // Wrong worker, wrong device and a foreign row.
    let worker = try Semaprax.snapshot_identity(4, 1, 8, 3, 1, 3, 1, 8)
    require(worker == 4, "wrong worker")
    let device = try Semaprax.snapshot_identity(3, 1, 9, 3, 1, 3, 1, 8)
    require(device == 1, "wrong device")
    let foreignRow = try Semaprax.snapshot_row(7, 2, 1, 0, 10)
    require(!foreignRow, "foreign row admitted")

    // A valid publication allows one reading to be captured.
    let identity = try Semaprax.snapshot_identity(3, 1, 8, 3, 1, 3, 1, 8)
    require(identity == 0, "matching identity")
    let row = try Semaprax.snapshot_row(7, 1, 1, 0, 10)
    require(row, "valid row")
    let started = snapshot
    let fresh = try Semaprax.snapshot_refresh(snapshot, started, 200)
    require(fresh == 0, "current reply")
    let oneRow = try Semaprax.snapshot_can_publish(snapshot, 1)
    require(oneRow, "one row refused")
    snapshot = try Semaprax.snapshot_publish(snapshot, 1)
    let valid = try Semaprax.snapshot_valid(snapshot, 1)
    require(valid, "published snapshot")
    let current = try Semaprax.snapshot_access(snapshot)
    require(current == 1, "published access")
    let sequence = try Semaprax.outbox_next(outbox)
    let entry = try Semaprax.entry_pack(7, 82, 0)
    outbox = try capture(snapshot, outbox)
    let captured = try Semaprax.outbox_pending(outbox)
    require(captured == 1, "captured reading")

    // A reply to the refresh started before that publication is stale.
    let stale = try Semaprax.snapshot_refresh(snapshot, started, 200)
    require(stale == 3, "stale reply")

    // A denied refresh holds the snapshot and blocks capture.
    let denied = try Semaprax.snapshot_refresh(snapshot, snapshot, 401)
    require(denied == 1, "denied refresh")
    snapshot = try Semaprax.snapshot_hold(snapshot)
    let held = try Semaprax.snapshot_access(snapshot)
    require(held == 2, "held access")
    let pending = outbox
    outbox = try capture(snapshot, outbox)
    require(outbox == pending, "capture while held")

    // Reauthorization restores capture and keeps the pending reading.
    let reauthorized = try Semaprax.snapshot_refresh(snapshot, snapshot, 200)
    require(reauthorized == 0, "reauthorized reply")
    snapshot = try Semaprax.snapshot_publish(snapshot, 1)
    let restored = try Semaprax.snapshot_may_capture(snapshot, 7, 7, 1, 1)
    require(restored, "capture after reauthorization")
    let preserved = try Semaprax.outbox_pending(outbox)
    require(preserved == 1, "pending reading preserved")
    let matches = try Semaprax.entry_matches(entry, 7, 82, 0)
    require(matches, "pending entry content")

    // The server's confirmation then clears it.
    let reply = try Semaprax.sync_reply(201)
    require(reply == 0, "confirmed reply")
    outbox = try Semaprax.outbox_acknowledge(outbox, sequence)
    let remaining = try Semaprax.outbox_pending(outbox)
    require(remaining == 0, "acknowledged reading")

    print("field snapshot Swift ok")
} catch {
    fatalError("unexpected error: \(error)")
}
