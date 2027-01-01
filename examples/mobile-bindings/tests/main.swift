func require(_ condition: Bool, _ message: String) {
    guard condition else { fatalError(message) }
}

func expectFailure(_ domain: UInt32, _ code: UInt32, _ body: () throws -> Void) {
    do {
        try body()
        fatalError("expected failure")
    } catch let failure as SemapraxFailure {
        require(failure.domain == domain && failure.code == code, "unexpected failure")
    } catch {
        fatalError("unexpected error: \(error)")
    }
}

do {
    let maxTicket: Int64 = 2_305_843_009_213_693_951
    let waiting = try Semaprax.step(0, 0, maxTicket)
    require(waiting == Int64.max - 2, "maximum ticket start")
    let staleFinish = try Semaprax.step(waiting, 2, 1)
    require(staleFinish == waiting, "stale finish")
    let wrongCancel = try Semaprax.step(waiting, 1, 1)
    require(wrongCancel == waiting, "wrong cancellation")
    let visible = try Semaprax.step(waiting, 2, maxTicket)
    require(visible == Int64.max - 1, "maximum ticket finish")
    let cancelled = try Semaprax.step(visible, 1, maxTicket)
    require(cancelled == Int64.max - 3, "matching cancellation")
    let replayed = try Semaprax.step(cancelled, 0, maxTicket)
    require(replayed == cancelled, "high-water mark")
    expectFailure(1, 1) { _ = try Semaprax.step(0, 0, 0) }
    expectFailure(1, 1) { _ = try Semaprax.step(0, 3, 1) }
    expectFailure(1, 1) { _ = try Semaprax.step(Int64.min, 0, 1) }
    expectFailure(2, 1) { _ = try Semaprax.increment(Int64.max) }
    let minIncrement = try Semaprax.increment(Int64.min)
    require(minIncrement == Int64.min + 1, "minimum increment")
    let yes = try Semaprax.positive(true, Int64.max)
    let no = try Semaprax.positive(true, Int64.min)
    let disabled = try Semaprax.positive(false, Int64.max)
    require(yes && !no && !disabled, "boolean bridge")
    let answer = try Semaprax.answer()
    require(answer == 42, "zero-argument result")
    let recovered = try Semaprax.step(0, 0, 1)
    require(recovered == 5, "recovery after failure")
    print("mobile Swift bindings ok")
} catch {
    fatalError("unexpected error: \(error)")
}
