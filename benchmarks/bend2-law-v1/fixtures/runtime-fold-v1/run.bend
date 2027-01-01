import Base

def fold(steps: Nat, seed: Nat) -> Nat:
  match steps:
    case 0n:
      seed
    case 1n+(+rest):
      fold(rest, Nat.mod(Nat.add(Nat.mul(seed, 31n), rest), 1000003n))

def main() -> IO(Unit):
  a = fold(9000001n, 1n)
  b = fold(700007n, 17n)
  IO.print(Nat.show(fold(Nat.add(5000003n, b), a)))
