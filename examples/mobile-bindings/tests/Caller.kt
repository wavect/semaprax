package dev.semaprax

private fun failure(domain: Int, code: Long? = null, call: () -> Unit) {
    try {
        call()
    } catch (error: SemapraxFailure) {
        check(error.domain == domain)
        if (code != null) check(error.code == code)
        return
    }
    error("expected SemapraxFailure")
}

fun main(args: Array<String>) {
    require(args.size == 1 && java.io.File(args[0]).isAbsolute)
    System.load(args[0])

    check(Semaprax.answer() == 42L)
    check(Semaprax.positive(true, Long.MAX_VALUE))
    check(!Semaprax.positive(false, Long.MAX_VALUE))
    check(!Semaprax.positive(true, 0L))
    check(!Semaprax.positive(true, Long.MIN_VALUE))
    check(Semaprax.increment(Long.MIN_VALUE) == Long.MIN_VALUE + 1L)
    check(Semaprax.increment(Long.MAX_VALUE - 1L) == Long.MAX_VALUE)
    failure(2, 1L) { Semaprax.increment(Long.MAX_VALUE) }
    check(Semaprax.increment(-1L) == 0L)

    val waiting = Semaprax.step(0L, 0L, 2L)
    check(waiting == 9L)
    check(Semaprax.step(waiting, 2L, 1L) == waiting)
    check(Semaprax.step(waiting, 1L, 1L) == waiting)
    check(Semaprax.step(waiting, 0L, 1L) == waiting)
    check(Semaprax.step(waiting, 2L, 2L) == 10L)
    check(Semaprax.step(waiting, 1L, 2L) == 8L)
    check(Semaprax.step(8L, 0L, 2L) == 8L)

    val maxTicket = 2305843009213693951L
    val maxWaiting = Semaprax.step(0L, 0L, maxTicket)
    check(maxWaiting == Long.MAX_VALUE - 2L)
    check(Semaprax.step(maxWaiting, 2L, maxTicket) == Long.MAX_VALUE - 1L)
    check(Semaprax.step(maxWaiting, 1L, maxTicket) == Long.MAX_VALUE - 3L)
    failure(1, 1L) { Semaprax.step(3L, 0L, 1L) }
    failure(1, 1L) { Semaprax.step(Long.MIN_VALUE, 0L, 1L) }
    failure(1, 1L) { Semaprax.step(0L, -1L, 1L) }
    failure(1, 1L) { Semaprax.step(0L, 3L, 1L) }
    failure(1, 1L) { Semaprax.step(0L, 0L, 0L) }
    failure(1, 1L) { Semaprax.step(0L, 0L, maxTicket + 1L) }
    check(Semaprax.step(0L, 0L, 1L) == 5L)
    check(Semaprax.answer() == 42L)
    println("mobile Kotlin bindings ok")
}
