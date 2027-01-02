package dev.semaprax

private fun contractFailure(call: () -> Unit) {
    try {
        call()
    } catch (error: SemapraxFailure) {
        check(error.domain == 1 && error.code == 1L)
        return
    }
    error("expected SemapraxFailure")
}

// Synthetic worker 3, team 1, device 8 and assignment 7.
fun main(args: Array<String>) {
    require(args.size == 1 && java.io.File(args[0]).isAbsolute)
    System.load(args[0])

    // Arguments: session worker and team, device row, then the stored identity.
    check(Semaprax.snapshot_identity(3L, 1L, 8L, 3L, 1L, 3L, 1L, 8L) == 0L)
    check(Semaprax.snapshot_identity(4L, 1L, 8L, 3L, 1L, 3L, 1L, 8L) == 4L)
    check(Semaprax.snapshot_identity(3L, 1L, 9L, 3L, 1L, 3L, 1L, 8L) == 1L)
    check(Semaprax.snapshot_row(7L, 1L, 1L, 0L, 10L))
    check(!Semaprax.snapshot_row(7L, 2L, 1L, 0L, 10L))

    // An invalid count fails, and the next call still succeeds.
    check(Semaprax.snapshot_valid(0L, 0L))
    check(!Semaprax.snapshot_can_publish(0L, 33L))
    contractFailure { Semaprax.snapshot_publish(0L, 33L) }
    check(Semaprax.snapshot_refresh(0L, 0L, 200L) == 0L)
    check(Semaprax.snapshot_can_publish(0L, 1L))
    val ready = Semaprax.snapshot_publish(0L, 1L)
    check(ready == 5L)
    check(Semaprax.snapshot_valid(ready, 1L))
    check(Semaprax.snapshot_access(ready) == 1L)

    // A reply to the refresh that started before this publication is stale.
    check(Semaprax.snapshot_refresh(ready, 0L, 200L) == 3L)

    // Capture one reading against the cached assignment.
    check(Semaprax.snapshot_may_capture(ready, 7L, 7L, 1L, 1L))
    check(!Semaprax.snapshot_may_capture(ready, 7L, 8L, 1L, 1L))
    check(Semaprax.outbox_can_capture(0L))
    val sequence = Semaprax.outbox_next(0L)
    val entry = Semaprax.entry_pack(7L, 82L, 0L)
    val outbox = Semaprax.outbox_capture(0L)
    check(Semaprax.outbox_pending(outbox) == 1L)

    // A denied refresh holds the snapshot and refuses capture.
    check(Semaprax.snapshot_refresh(ready, ready, 401L) == 1L)
    val held = Semaprax.snapshot_hold(ready)
    check(held == 6L)
    check(Semaprax.snapshot_valid(held, 1L))
    check(Semaprax.snapshot_access(held) == 2L)
    check(!Semaprax.snapshot_may_capture(held, 7L, 7L, 1L, 1L))
    check(Semaprax.outbox_pending(outbox) == 1L)

    // Reauthorization restores capture with the reading still pending.
    check(Semaprax.snapshot_identity(3L, 1L, 8L, 3L, 1L, 3L, 1L, 8L) == 0L)
    check(Semaprax.snapshot_refresh(held, held, 200L) == 0L)
    check(Semaprax.snapshot_can_publish(held, 1L))
    val restored = Semaprax.snapshot_publish(held, 1L)
    check(restored == 9L)
    check(Semaprax.snapshot_access(restored) == 1L)
    check(Semaprax.snapshot_may_capture(restored, 7L, 7L, 1L, 1L))
    check(Semaprax.outbox_valid(outbox))
    check(Semaprax.outbox_pending(outbox) == 1L)
    check(Semaprax.entry_matches(entry, 7L, 82L, 0L))

    // Only an accepted reply acknowledges it. A repeat changes nothing.
    check(Semaprax.sync_reply(201L) == 0L)
    val synced = Semaprax.outbox_acknowledge(outbox, sequence)
    check(Semaprax.outbox_pending(synced) == 0L)
    check(Semaprax.outbox_acknowledged(synced) == 1L)
    check(Semaprax.outbox_acknowledge(synced, sequence) == synced)
    println("field snapshot Kotlin ok")
}
