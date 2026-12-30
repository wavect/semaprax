import Base

def init(count: Nat, a: Array<U32>) -> Array<U32>:
  match count:
    case 0n:
      a
    case 1n+(+rest):
      +i = U32.from_nat(rest)
      init(rest, Array.set(U32, a, i, U32.mod(U32.add(U32.mul(i, 37), 11), 256)))

def join(lo: U32, r: Array<U32> & U32) -> Array<U32> & U32:
  (a, hi) = r
  (a, U32.add(lo, U32.mul(hi, 256)))

def read16(+i: U32, r: Array<U32> & U32) -> Array<U32> & U32:
  (a, lo) = r
  join(lo, Array.get(U32, a, U32.add(i, 1)))

def join32(lo: U32, r: Array<U32> & U32) -> Array<U32> & U32:
  (a, hi) = r
  (a, U32.add(lo, U32.mul(hi, 65536)))

def tail(i: U32, even: Bool, r: Array<U32> & U32) -> Array<U32> & U32:
  match even:
    case True{}:
      r
    case False{}:
      (a, lo) = r
      +j = U32.add(i, 2)
      join32(lo, read16(j, Array.get(U32, a, j)))

def update(acc: U32, word: U32) -> U32:
  U32.mod(U32.add(acc, U32.mod(word, 65521)), 1000003)

def walk(count: Nat, r: Array<U32> & U32, acc: U32) -> U32:
  match count:
    case 0n:
      (a, word) = r
      update(acc, word)
    case 1n+(+rest):
      (a, word) = r
      +i = U32.from_nat(1n+rest)
      +j = U32.mod(i, 29)
      even = U32.is_eq(U32.mod(i, 2), 0)
      next = tail(j, even, read16(j, Array.get(U32, a, j)))
      walk(rest, next, update(acc, word))

def main() -> IO(Unit):
  a = init(32n, Array.new(U32, 5n, 0))
  IO.print(U32.show(walk(1000000n, (a, 0), 17)))
