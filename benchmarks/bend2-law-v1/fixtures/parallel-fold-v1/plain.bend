import Base

def walk(count: Nat, acc: U32) -> U32:
  match count:
    case 0n:
      acc
    case 1n+(+rest):
      walk(rest, ((acc * 31 : U32) + U32.from_nat(rest) : U32))

def fold(seed: U32) -> U32:
  walk(12000000n, seed)

def combine(x: U32, y: U32) -> U32:
  a = fold(x)
  b = fold(y)
  ((a * 3 : U32) + b : U32)

def main() -> IO(Unit):
  IO.print(U32.show(combine(1, 17)))
