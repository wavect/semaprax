const word = (number) => "word" + number;
const counts = new Map();
let seed = 7;
for (let i = 0; i < 500000; i++) {
  seed = (seed * 1103 + 12345) % 1000003;
  const key = word(seed % 5000);
  counts.set(key, (counts.get(key) ?? 0) + 1);
}
let check = 0;
for (const key of [...counts.keys()].sort()) check = (check * 31 + counts.get(key)) % 1000003;
console.log(check);
