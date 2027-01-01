import Base

def low(n: U32) -> U32:
  (n / 2 : U32)

def high(+n: U32) -> U32:
  (n - (n / 2 : U32) : U32)

def step(+n: U32, acc: U32, rare: Bool) -> U32:
  match rare:
    case True{}:
      a = low(n)
      b = high(n)
      (a + b : U32)
    case False{}:
      ((acc * 31 : U32) + n : U32)

def walk(count: Nat, acc: U32, +rare: Bool) -> U32:
  match count:
    case 0n:
      acc
    case 1n+(+rest):
      match rest:
        case 0n:
          step(0, acc, rare)
        case 1n+(+tail):
          first = step((U32.from_nat(tail) + 1 : U32), acc, rare)
          walk(tail, step(U32.from_nat(tail), first, rare), rare)

def main() -> IO(Unit):
  IO.print(U32.show(walk(12000000n, 1, False{})))
