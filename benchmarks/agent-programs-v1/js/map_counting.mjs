const counts = new Map();
let seed = 7;
for (let i = 0; i < 2000000; i++) {
  seed = (seed * 1103 + 12345) % 65536;
  const key = String(seed % 200);
  counts.set(key, (counts.get(key) ?? 0) + 1);
}
let check = 0;
for (const key of [...counts.keys()].sort()) check = (check * 31 + counts.get(key)) % 1000003;
console.log(check);
