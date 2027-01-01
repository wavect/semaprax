import Base

def scan(count: Nat, +s: String, acc: Nat) -> Nat:
  match count:
    case 0n:
      acc
    case 1n+(+rest):
      scan(rest, s, Nat.add(acc, String.ends_with.len(s, 0n)))

def main() -> IO(Unit):
  +s = String.repeat("aé日🙂", 4096n)
  IO.print(Nat.show(scan(256n, s, 0n)))
