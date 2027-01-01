import Base

def scan(count: Nat, r: Array<U32> & U32, acc: U32) -> U32:
  match count:
    case 0n:
      (a, found) = r
      U32.add(acc, found)
    case 1n+(+rest):
      (a, found) = r
      next = Array.find_byte(a, U32.from_nat(rest), 32770, 10)
      scan(rest, next, U32.add(acc, found))

def main() -> IO(Unit):
  a = Array.new(U32, 14n, 1633771873)
  b = Array.set(U32, a, 4096, 1633771786)
  c = Array.set(U32, b, 8192, 1633749601)
  IO.print(U32.show(scan(32771n, (c, 0), 0)))
