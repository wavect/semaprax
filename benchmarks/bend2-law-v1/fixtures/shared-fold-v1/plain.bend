import Base

def modulus() -> Nat:
  Nat.sub(Nat.mul(4194304n, 2097152n), 57n)

def walk(count: Nat, acc: Nat) -> Nat:
  match count:
    case 0n:
      acc
    case 1n+(+rest):
      walk(rest, Nat.mod(Nat.add(Nat.mul(acc, 31n), rest), modulus()))

def fold(seed: Nat) -> Nat:
  walk(12000000n, seed)

def combine(x: Nat, y: Nat) -> Nat:
  a = fold(x)
  b = fold(y)
  Nat.mod(Nat.add(Nat.mul(a, 3n), b), modulus())

def main() -> IO(Unit):
  IO.print(Nat.show(combine(1n, 17n)))
